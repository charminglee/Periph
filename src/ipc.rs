use std::ptr::null_mut;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use device_core::gamepad::{GamepadCommand, GamepadSnapshot};
use device_core::keyboard::{KeyboardCommand, KeyboardSnapshot};
use device_core::{Command, Snapshot};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;
use windows::core::HSTRING;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

use crate::launch::user_sid;

const NAME: &str = r"\\.\pipe\Periph.v2";
const KEYBOARD_NAME: &str = r"\\.\pipe\Periph.Keyboard.v4";
const GAMEPAD_NAME: &str = r"\\.\pipe\Periph.Gamepad.v4";
const VERSION: u8 = 4;
const MAX_FRAME: usize = 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Request<C=Command> {
    version:        u8,
    pub id:         u64,
    pub generation: u64,
    pub command:    C,
}

impl<C> Request<C> {
    pub fn new(id: u64, generation: u64, command: C) -> Self {
        Self {
            version: VERSION,
            id,
            generation,
            command,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Reply<S=Snapshot> {
    version:   u8,
    pub id:    u64,
    pub state: S,
    pub error: Option<String>,
}

impl<S> Reply<S> {
    pub fn new(id: u64, state: S, error: Option<String>) -> Self {
        Self {
            version: VERSION,
            id,
            state,
            error,
        }
    }
}

pub type Job<C=Command, S=Snapshot> = (Request<C>, oneshot::Sender<Reply<S>>);
pub type Queue<C=Command, S=Snapshot> = mpsc::Sender<Job<C, S>>;
pub type KeyboardRequest = Request<KeyboardCommand>;
pub type KeyboardReply = Reply<KeyboardSnapshot>;
pub type KeyboardQueue = Queue<KeyboardCommand, KeyboardSnapshot>;
pub type GamepadQueue = Queue<GamepadCommand, GamepadSnapshot>;

async fn send(stream: &mut (impl AsyncWrite+Unpin), value: &impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(value)?;
    ensure!(data.len() <= MAX_FRAME, "消息过长");
    stream.write_u32_le(data.len() as u32).await?;
    stream.write_all(&data).await?;
    Ok(())
}

async fn receive<T: DeserializeOwned>(stream: &mut (impl AsyncRead+Unpin)) -> Result<T> {
    let len = stream.read_u32_le().await? as usize;
    ensure!(len <= MAX_FRAME, "消息过长");
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn create(name: &str, first: bool) -> Result<NamedPipeServer> {
    // 提权后的默认所有者可能是管理员组。只允许同一用户的中等及以上完整性进程读写。
    let access = HSTRING::from(format!("D:P(A;;GRGW;;;{})S:(ML;;NWNR;;;ME)", user_sid()?));
    unsafe {
        let mut descriptor = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(access.as_ptr(), 1, &mut descriptor, null_mut()) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let mut attrs = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let pipe = ServerOptions::new()
            .reject_remote_clients(true)
            .first_pipe_instance(first)
            .create_with_security_attributes_raw(name, (&raw mut attrs).cast());
        LocalFree(descriptor);
        Ok(pipe?)
    }
}

async fn session<C: DeserializeOwned, S: Clone+Serialize>(
    pipe: NamedPipeServer,
    queue: Queue<C, S>,
    mut state: watch::Receiver<S>,
) -> Result<()> {
    let (mut read, mut write) = tokio::io::split(pipe);
    let initial = state.borrow_and_update().clone();
    send(&mut write, &Reply::new(0, initial, None)).await?;
    loop {
        let incoming = receive::<Request<C>>(&mut read);
        tokio::pin!(incoming);
        let request = loop {
            tokio::select! {
                request = &mut incoming => break request?,
                changed = state.changed() => {
                    changed?;
                    let snapshot = state.borrow_and_update().clone();
                    let event = Reply::new(0, snapshot, None);
                    timeout(Duration::from_secs(3), send(&mut write, &event)).await??;
                }
            }
        };
        ensure!(request.version == VERSION && request.id > 0, "IPC 版本或请求 ID 无效");
        let (tx, rx) = oneshot::channel();
        queue
            .send((request, tx))
            .await
            .map_err(|_| anyhow::anyhow!("后台已退出"))?;
        send(&mut write, &rx.await?).await?;
    }
}

pub async fn serve(queue: Queue, state: watch::Receiver<Snapshot>) -> Result<()> {
    serve_pipe(NAME, queue, state).await
}

pub async fn serve_keyboard(queue: KeyboardQueue, state: watch::Receiver<KeyboardSnapshot>) -> Result<()> {
    serve_pipe(KEYBOARD_NAME, queue, state).await
}

pub async fn serve_gamepads(queue: GamepadQueue, state: watch::Receiver<GamepadSnapshot>) -> Result<()> {
    serve_pipe(GAMEPAD_NAME, queue, state).await
}

async fn serve_pipe<C, S>(name: &str, queue: Queue<C, S>, state: watch::Receiver<S>) -> Result<()>
where
    C: DeserializeOwned+Send+'static,
    S: Clone+Serialize+Send+Sync+'static,
{
    let mut pipe = create(name, true)?;
    loop {
        pipe.connect().await?;
        let next = create(name, false)?;
        let tx = queue.clone();
        let rx = state.clone();
        tokio::spawn(async move {
            if let Err(e) = session(pipe, tx, rx).await {
                tracing::debug!("{e:#}")
            }
        });
        pipe = next;
    }
}

pub type Client = DeviceClient<Command, Snapshot>;
pub type KeyboardClient = DeviceClient<KeyboardCommand, KeyboardSnapshot>;
pub type GamepadClient = DeviceClient<GamepadCommand, GamepadSnapshot>;

impl GamepadClient {
    pub async fn connect() -> Result<Self> {
        Self::from_pipe(ClientOptions::new().open(GAMEPAD_NAME)?).await
    }

    pub async fn list() -> Result<GamepadSnapshot> {
        match ClientOptions::new().open(GAMEPAD_NAME) {
            Ok(pipe) => {
                let mut client = Self::from_pipe(pipe).await?;
                let reply = client.command(0, GamepadCommand::Refresh).await?;
                if let Some(error) = reply.error {
                    bail!("{error}")
                }
                Ok(reply.state)
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => crate::worker::gamepad::list(),
            Err(e) => Err(e.into()),
        }
    }
}

enum Transport<C, S> {
    Pipe {
        pipe:   tokio::io::WriteHalf<NamedPipeClient>,
        events: mpsc::Receiver<Result<Reply<S>>>,
    },
    Direct(Queue<C, S>),
}

pub struct DeviceClient<C, S> {
    transport: Transport<C, S>,
    pub state: S,
    next:      u64,
}

impl Client {
    pub async fn connect() -> Result<Self> {
        Self::from_pipe(ClientOptions::new().open(NAME)?).await
    }
}

impl KeyboardClient {
    pub async fn connect() -> Result<Self> {
        Self::from_pipe(ClientOptions::new().open(KEYBOARD_NAME)?).await
    }

    pub async fn connect_or_direct() -> Result<Self> {
        match ClientOptions::new().open(KEYBOARD_NAME) {
            Ok(pipe) => Self::from_pipe(pipe).await,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let (queue, state, _) = crate::worker::keyboard::start(false)?;
                let initial = state.borrow().clone();
                Ok(Self {
                    transport: Transport::Direct(queue),
                    state:     initial,
                    next:      1,
                })
            },
            Err(e) => Err(e.into()),
        }
    }
}

impl<C: Serialize, S: Clone+DeserializeOwned+Send+'static> DeviceClient<C, S> {
    async fn from_pipe(mut pipe: NamedPipeClient) -> Result<Self> {
        let hello: Reply<S> = timeout(Duration::from_secs(3), receive(&mut pipe)).await??;
        ensure!(
            hello.version == VERSION && hello.id == 0,
            "后台版本不兼容，请退出旧版托盘后台再启动 Periph"
        );
        let (mut reader, pipe) = tokio::io::split(pipe);
        let (tx, events) = mpsc::channel(8);
        tokio::spawn(async move {
            loop {
                let reply = tokio::select! {
                    _ = tx.closed() => break,
                    reply = receive::<Reply<S>>(&mut reader) => reply,
                };
                let failed = reply.is_err();
                if tx.send(reply).await.is_err() || failed {
                    break;
                }
            }
        });
        Ok(Self {
            transport: Transport::Pipe { pipe, events },
            state:     hello.state,
            next:      1,
        })
    }

    pub async fn update(&mut self) -> Result<()> {
        let Transport::Pipe { events, .. } = &mut self.transport else {
            bail!("直连模式不推送事件")
        };
        let event = events.recv().await.context("后台已退出")??;
        ensure!(event.version == VERSION && event.id == 0, "后台消息不匹配");
        self.state = event.state;
        Ok(())
    }

    pub async fn command(&mut self, generation: u64, command: C) -> Result<Reply<S>> {
        let id = self.next;
        self.next += 1;
        let request = Request::new(id, generation, command);
        let events = match &mut self.transport {
            Transport::Direct(queue) => {
                let (tx, rx) = oneshot::channel();
                queue
                    .send((request, tx))
                    .await
                    .map_err(|_| anyhow::anyhow!("键盘线程已退出"))?;
                let reply = rx.await?;
                self.state = reply.state.clone();
                return Ok(reply);
            },
            Transport::Pipe { pipe, events } => {
                send(pipe, &request).await?;
                events
            },
        };
        loop {
            let reply: Reply<S> = timeout(Duration::from_secs(30), events.recv())
                .await
                .context("后台未及时响应")?
                .context("后台已退出")??;
            ensure!(reply.version == VERSION, "不兼容的后台版本");
            self.state = reply.state.clone();
            if reply.id == id {
                return Ok(reply);
            }
            if reply.id != 0 {
                bail!("后台回复序号错误")
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/ipc.rs"]
mod tests;
