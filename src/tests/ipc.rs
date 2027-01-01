use super::*;
use crate::keyboard_sample as sample;

#[tokio::test]
async fn same_user_can_read_and_write_across_pipe_instances() {
    let name = format!(r"\\.\pipe\Periph.test.{}", std::process::id());
    let mut pipe = create(&name, true).unwrap();
    for id in 1..=2 {
        let mut client = ClientOptions::new().open(&name).unwrap();
        pipe.connect().await.unwrap();
        let next = create(&name, false).unwrap();
        send(&mut client, &Request::new(id, 0, Command::Refresh)).await.unwrap();
        let request: Request = receive(&mut pipe).await.unwrap();
        assert_eq!(request.id, id);
        send(&mut pipe, &request.id).await.unwrap();
        assert_eq!(receive::<u64>(&mut client).await.unwrap(), id);
        pipe = next;
    }
}

#[tokio::test]
async fn bounded_frames() {
    let (mut a, mut b) = tokio::io::duplex(512);
    send(&mut a, &Request::new(3, 7, Command::Refresh)).await.unwrap();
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

#[tokio::test]
async fn gamepad_pipe_preserves_full_container_ids_and_isolates_metadata_from_input() {
    let name = format!(r"\\.\pipe\Periph.test.gamepad.{}", std::process::id());
    let server = create(&name, true).unwrap();
    let pipe = ClientOptions::new().open(&name).unwrap();
    server.connect().await.unwrap();
    let (queue, mut jobs) = mpsc::channel::<Job<GamepadCommand, GamepadSnapshot>>(2);
    let (states, watcher) = watch::channel(GamepadSnapshot::default());
    let _session = tokio::spawn(session(server, queue, watcher));
    let mut client = GamepadClient::from_pipe(pipe).await.unwrap();
    states.send_modify(|s| {
        s.devices.push(device_core::gamepad::Gamepad {
            id: 2,
            generation: 17,
            container: Some(u128::MAX - 1),
            product_name: Some("DualSense Wireless Controller".into()),
            color_code: Some("ZE".into()),
            ..Default::default()
        })
    });
    client.update().await.unwrap();
    assert_eq!(client.state.devices[0].container, Some(u128::MAX - 1));
    assert_eq!(
        client.state.devices[0].product_name.as_deref(),
        Some("DualSense Wireless Controller")
    );
    let (reply, ()) = tokio::join!(
        client.command(
            17,
            GamepadCommand::Rename {
                id:   2,
                name: "一号".into(),
            }
        ),
        async {
            let (request, tx) = jobs.recv().await.unwrap();
            assert_eq!(request.generation, 17);
            assert!(matches!(request.command, GamepadCommand::Rename { id: 2, .. }));
            let _ = tx.send(Reply::new(request.id, states.borrow().clone(), None));
        }
    );
    assert_eq!(reply.unwrap().state.devices[0].color_code.as_deref(), Some("ZE"));
}

#[tokio::test]
async fn keyboard_delivers_snapshots_and_correlated_replies_on_a_separate_pipe() {
    let name = format!(r"\\.\pipe\Periph.test.keyboard.{}", std::process::id());
    let server = create(&name, true).unwrap();
    let pipe = ClientOptions::new().open(&name).unwrap();
    server.connect().await.unwrap();
    let (queue, mut jobs) = mpsc::channel::<Job<KeyboardCommand, KeyboardSnapshot>>(2);
    let (states, watcher) = watch::channel(sample::snapshot());
    let session = tokio::spawn(session(server, queue, watcher));
    let mut client = KeyboardClient::from_pipe(pipe).await.unwrap();
    assert_eq!(client.state, sample::snapshot());
    states.send_modify(|s| s.generation += 1);
    client.update().await.unwrap();
    assert_eq!(client.state.generation, 4);
    let (reply, ()) = tokio::join!(client.command(3, KeyboardCommand::SelectSlot(2)), async {
        let (request, response) = jobs.recv().await.unwrap();
        assert_eq!((request.id, request.generation), (1, 3));
        assert_eq!(request.command, KeyboardCommand::SelectSlot(2));
        let _ = response.send(KeyboardReply::new(
            1,
            states.borrow().clone(),
            Some("状态已变化".into()),
        ));
    });
    assert_eq!(reply.unwrap().error.as_deref(), Some("状态已变化"));
    assert_eq!(client.state.generation, 4);
    drop(client);
    assert!(
        timeout(Duration::from_secs(2), session)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
}

#[tokio::test]
async fn v3_commands_never_enter_the_keyboard_queue() {
    let name = format!(r"\\.\pipe\Periph.test.old.{}", std::process::id());
    let server = create(&name, true).unwrap();
    let mut pipe = ClientOptions::new().open(&name).unwrap();
    server.connect().await.unwrap();
    let (tx, mut rx) = mpsc::channel::<Job<KeyboardCommand, KeyboardSnapshot>>(1);
    let (_states, watcher) = watch::channel(KeyboardSnapshot::default());
    let task = tokio::spawn(session(server, tx, watcher));
    let hello: KeyboardReply = receive(&mut pipe).await.unwrap();
    assert_eq!(hello.version, 4);
    let mut request = KeyboardRequest::new(1, 3, KeyboardCommand::SelectSlot(4));
    request.version = 3;
    send(&mut pipe, &request).await.unwrap();
    assert!(task.await.unwrap().is_err());
    assert!(rx.recv().await.is_none());
}
