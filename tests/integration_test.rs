// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use sigmaos_cinnamon_settings_daemon::{Service, ServiceState};

#[test]
fn service_lifecycle_transitions_cleanly() {
    // Arrange
    let mut svc = Service::new("sigma-settings").expect("service");

    // Act & Assert
    assert_eq!(svc.state(), ServiceState::Idle);
    svc.start().expect("start");
    assert_eq!(svc.state(), ServiceState::Running);
    svc.stop().expect("stop");
    assert_eq!(svc.state(), ServiceState::Stopped);
}
