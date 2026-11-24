//! The no-network WFP filter's elevated control (#441): the same filter keyed on a capability
//! no container carries, held for `FIN_WFP_HOLD_SECS` seconds. Run elevated, by hand, while the
//! non-elevated escape tests run: they must then see what they see without any filter (a
//! closed port answers `WSAECONNREFUSED`), which shows the filter matches by the capability,
//! not by "is a container". `fin-sandbox-exec --network hold <secs>` holds the real one.
#![cfg(windows)]

use fin_sandbox::windows::wfp;

#[test]
#[ignore = "elevated only: run by hand (#441)"]
fn hold_for_another_capability() {
    let secs: u64 = std::env::var("FIN_WFP_HOLD_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let held =
        wfp::hold("finisher-no-network-control").expect("an elevated token adds a dynamic filter");
    // Outside a container nothing changes.
    let l = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    std::net::TcpStream::connect_timeout(
        &l.local_addr().unwrap(),
        std::time::Duration::from_secs(3),
    )
    .unwrap();
    println!("held the control filter for {secs} s");
    std::thread::sleep(std::time::Duration::from_secs(secs));
    drop(held);
}
