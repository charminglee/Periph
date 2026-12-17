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
