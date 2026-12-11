//! 真机联调：同机起两个发现实例，应该互相看见。
//!
//! 依赖 UDP 广播（防火墙可能挡），默认不跑：
//! `cargo test -p ls-core --test discovery -- --ignored --nocapture`

use std::time::{Duration, Instant};

use ls_core::discovery::Discovery;

fn wait_until(mut check: impl FnMut() -> bool, limit: Duration) -> bool {
    let start = Instant::now();

    while start.elapsed() < limit {
        if check() {
            return true;
        }

        std::thread::sleep(Duration::from_millis(100));
    }

    false
}

#[test]
#[ignore]
fn two_instances_see_each_other() {
    let a = Discovery::start("test-a", "甲", "windows", 0, true, "", 0, Vec::new()).unwrap();
    let b = Discovery::start("test-b", "乙", "mac", 0, true, "", 0, Vec::new()).unwrap();

    let seen = wait_until(
        || {
            a.peers().iter().any(|peer| peer.id == "test-b")
                && b.peers().iter().any(|peer| peer.id == "test-a")
        },
        Duration::from_secs(8),
    );

    assert!(
        seen,
        "8 秒内没互相发现：a={:?} b={:?}",
        a.peers(),
        b.peers()
    );
}

/// 跨网段：A 勾选了对端所在的网段，单播扫描过去，对方回名片后互相可见。
#[test]
#[ignore]
fn sweep_finds_peer_in_other_segment() {
    let a = Discovery::start(
        "sweep-a",
        "甲",
        "windows",
        0,
        true,
        "",
        0,
        vec!["127.0.0.0/24".into()],
    )
    .unwrap();
    let _b = Discovery::start("sweep-b", "乙", "linux", 0, true, "", 0, Vec::new()).unwrap();

    let seen = wait_until(
        || a.peers().iter().any(|peer| peer.id == "sweep-b"),
        Duration::from_secs(8),
    );

    assert!(
        seen,
        "单播扫描 8 秒内没发现对端：a={:?}",
        a.peers()
    );
}
