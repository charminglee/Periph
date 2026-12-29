use super::*;

#[test]
fn unelevated_launch_delegates_without_starting_a_second_worker() {
    let mut requested = false;
    let run = authorize_agent(false, None, || {
        requested = true;
        Ok(())
    })
    .unwrap();
    assert!(requested);
    assert!(!run);
    assert!(authorize_agent(true, None, || unreachable!()).unwrap());
}

#[test]
fn cancelled_elevation_does_not_fall_back_to_a_normal_worker() {
    let error = authorize_agent(false, None, || {
        Err(io::Error::from_raw_os_error(ERROR_CANCELLED as i32).into())
    })
    .unwrap_err();
    assert_eq!(
        error.downcast_ref::<io::Error>().unwrap().raw_os_error(),
        Some(ERROR_CANCELLED as i32)
    );
}

#[test]
fn relaunch_requires_elevation_and_the_original_account_without_prompting_again() {
    let arg = format!("--elevated={}", user_sid().unwrap());
    let request = Some(OsStr::new(&arg));
    assert!(authorize_agent(true, request, || unreachable!()).unwrap());
    assert!(authorize_agent(false, request, || unreachable!()).is_err());
    let other = Some(OsStr::new("--elevated=S-1-0-0"));
    assert!(authorize_agent(true, other, || unreachable!()).is_err());
}
