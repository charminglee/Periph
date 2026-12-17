use anyhow::{Context, Result, bail, ensure};
use device_core::{Command, Snapshot};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{ptr::null_mut, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
    sync::{mpsc, oneshot, watch},
    time::timeout,
};
use windows_sys::{
    Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SECURITY_ATTRIBUTES,
        },
    },
    core::w,
};

const NAME: &str = r"\\.\pipe\PeripheralCenter.v2";
const VERSION: u8 = 2;
const MAX_FRAME: usize = 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Request {
    version: u8,
    pub id: u64,
    pub generation: u64,
    pub command: Command,
}

impl Request {
    pub fn new(id: u64, generation: u64, command: Command) -> Self {
        Self {
            version: VERSION,
            id,
            generation,
            command,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Reply {
    version: u8,
    pub id: u64,
    pub state: Snapshot,
    pub error: Option<String>,
}

impl Reply {
    pub fn new(id: u64, state: Snapshot, error: Option<String>) -> Self {
        Self {
            version: VERSION,
            id,
            state,
            error,
        }
    }
}

pub type Job = (Request, oneshot::Sender<Reply>);
pub type Queue = mpsc::Sender<Job>;

async fn send(stream: &mut (impl AsyncWrite + Unpin), value: &impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(value)?;
    ensure!(data.len() <= MAX_FRAME, "消息过长");
    stream.write_u32_le(data.len() as u32).await?;
    stream.write_all(&data).await?;
    Ok(())
}

async fn receive<T: DeserializeOwned>(stream: &mut (impl AsyncRead + Unpin)) -> Result<T> {
    let len = stream.read_u32_le().await? as usize;
    ensure!(len <= MAX_FRAME, "消息过长");
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn create(first: bool) -> Result<NamedPipeServer> {
    unsafe {
        let mut descriptor = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;;GA;;;OW)"),
            1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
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
            .create_with_security_attributes_raw(NAME, (&raw mut attrs).cast());
        LocalFree(descriptor);
        Ok(pipe?)
    }
}

async fn session(
    pipe: NamedPipeServer,
    queue: Queue,
    mut state: watch::Receiver<Snapshot>,
) -> Result<()> {
    let (mut read, mut write) = tokio::io::split(pipe);
    let initial = state.borrow_and_update().clone();
    send(&mut write, &Reply::new(0, initial, None)).await?;
    loop {
        let incoming = receive::<Request>(&mut read);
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
        ensure!(
            request.version == VERSION && request.id > 0,
            "IPC 版本或请求 ID 无效"
        );
        let (tx, rx) = oneshot::channel();
        queue
            .send((request, tx))
            .await
            .map_err(|_| anyhow::anyhow!("后台已退出"))?;
        send(&mut write, &rx.await?).await?;
    }
}

pub async fn serve(queue: Queue, state: watch::Receiver<Snapshot>) -> Result<()> {
    let mut pipe = create(true)?;
    loop {
        pipe.connect().await?;
        let next = create(false)?;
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

pub struct Client {
    pipe: tokio::io::WriteHalf<NamedPipeClient>,
    events: mpsc::Receiver<Result<Reply>>,
    pub state: Snapshot,
    next: u64,
}

impl Client {
    pub async fn connect() -> Result<Self> {
        let mut pipe = ClientOptions::new().open(NAME)?;
        let hello: Reply = timeout(Duration::from_secs(3), receive(&mut pipe)).await??;
        ensure!(
            hello.version == VERSION && hello.id == 0,
            "不兼容的后台版本"
        );
        let (mut reader, pipe) = tokio::io::split(pipe);
        let (tx, events) = mpsc::channel(8);
        tokio::spawn(async move {
            loop {
                let reply = receive::<Reply>(&mut reader).await;
                let failed = reply.is_err();
                if tx.send(reply).await.is_err() || failed {
                    break;
                }
            }
        });
        Ok(Self {
            pipe,
            events,
            state: hello.state,
            next: 1,
        })
    }
    pub async fn update(&mut self) -> Result<()> {
        let event = self.events.recv().await.context("后台已退出")??;
        ensure!(event.version == VERSION && event.id == 0, "后台消息不匹配");
        self.state = event.state;
        Ok(())
    }
    pub async fn command(&mut self, generation: u64, command: Command) -> Result<Reply> {
        let id = self.next;
        self.next += 1;
        send(&mut self.pipe, &Request::new(id, generation, command)).await?;
        loop {
            let reply: Reply = timeout(Duration::from_secs(30), self.events.recv())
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
mod tests {
    use super::*;
    #[tokio::test]
    async fn bounded_frames() {
        let (mut a, mut b) = tokio::io::duplex(512);
        send(&mut a, &Request::new(3, 7, Command::Refresh))
            .await
            .unwrap();
        let r: Request = receive(&mut b).await.unwrap();
        assert_eq!((r.id, r.generation), (3, 7));
        a.write_u32_le((MAX_FRAME + 1) as u32).await.unwrap();
        assert!(receive::<Request>(&mut b).await.is_err());
    }
    #[tokio::test]
    async fn truncated_messages_do_not_produce_commands() {
        let (mut a, mut b) = tokio::io::duplex(128);
        a.write_u32_le(100).await.unwrap();
        a.write_all(b"{}").await.unwrap();
        drop(a);
        assert!(receive::<Request>(&mut b).await.is_err());
    }
}
