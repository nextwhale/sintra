//! 网页设备接入：手机浏览器扫码后凭指纹 id 注册到宿主电脑，
//! 宿主把它捎带进 UDP 广播，让全网都把它当内网联系人。
//!
//! 宿主还替网页设备暂存别人发来的消息（outbox），手机轮询取走。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ls_proto::WebPeer;

/// 超过这个时间没心跳就认为手机页面已关闭
pub const ALIVE: Duration = Duration::from_secs(20);
/// 每台手机最多暂存的消息条数
const MAX_BOX: usize = 100;

/// 别人发给某台网页设备的一条消息
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pushed {
    pub seq: u64,
    /// 发送端给这条消息的编号，供接收端按 id 去重；可为空
    pub id: String,
    pub from: String,
    pub text: String,
}

#[derive(Default)]
struct Inner {
    peers: HashMap<String, (WebPeer, Instant)>,
    /// web id → (下一个序号, 待取消息)
    boxes: HashMap<String, (u64, Vec<Pushed>)>,
    /// web id → 手机已经取走的最大序号，发送端拿它判断是否送达
    acked: HashMap<String, u64>,
    /// web id → 浏览器的 X25519 公钥（hex）：收发文字用它做端到端加密；老页面没有
    pks: HashMap<String, String>,
}

/// 克隆便宜：内部是 Arc
#[derive(Clone, Default)]
pub struct WebHub {
    inner: Arc<Mutex<Inner>>,
}

impl WebHub {
    pub fn new() -> Self {
        Self::default()
    }

    /// 手机打开页面或心跳时调用
    pub fn register(&self, peer: WebPeer) {
        if peer.id.is_empty() {
            return;
        }

        if let Ok(mut inner) = self.inner.lock() {
            inner.peers.insert(peer.id.clone(), (peer, Instant::now()));
        }
    }

    /// 当前活着的网页设备，供发现线程捎带广播
    pub fn active(&self) -> Vec<WebPeer> {
        let Ok(inner) = self.inner.lock() else {
            return Vec::new();
        };

        inner
            .peers
            .values()
            .filter(|(_, at)| at.elapsed() <= ALIVE)
            .map(|(peer, _)| peer.clone())
            .collect()
    }

    /// 浏览器注册/刷新它的 X25519 公钥（hex）；空值不收
    pub fn set_pk(&self, id: &str, pk: &str) {
        if id.is_empty() || pk.is_empty() {
            return;
        }

        if let Ok(mut inner) = self.inner.lock() {
            inner.pks.insert(id.to_owned(), pk.to_owned());
        }
    }

    /// 某台网页设备的公钥：poll 下发/relay 收文时用它派生对称密钥
    pub fn pk_of(&self, id: &str) -> Option<String> {
        let Ok(inner) = self.inner.lock() else {
            return None;
        };

        inner.pks.get(id).cloned()
    }

    /// 替某台网页设备暂存一条消息，返回分配的序号；`mid` 是发送端的消息 id，可为空
    pub fn push(&self, id: &str, mid: &str, from: String, text: String) -> u64 {
        let Ok(mut inner) = self.inner.lock() else {
            return 0;
        };

        let entry = inner.boxes.entry(id.to_owned()).or_insert((1, Vec::new()));
        let seq = entry.0;
        entry.0 += 1;
        entry.1.push(Pushed {
            seq,
            id: mid.to_owned(),
            from,
            text,
        });

        if entry.1.len() > MAX_BOX {
            entry.1.remove(0);
        }

        seq
    }

    /// 手机轮询：取回 seq 大于 since 的消息，并带上最新序号；取走即视为送达
    pub fn poll(&self, id: &str, since: u64) -> (u64, Vec<Pushed>) {
        let Ok(mut inner) = self.inner.lock() else {
            return (since, Vec::new());
        };

        let out = match inner.boxes.get(id) {
            Some((next, msgs)) => (
                *next - 1,
                msgs.iter().filter(|msg| msg.seq > since).cloned().collect(),
            ),
            None => (since, Vec::new()),
        };

        let acked = inner.acked.entry(id.to_owned()).or_insert(0);
        *acked = (*acked).max(out.0);

        out
    }

    /// 某台网页设备已确认取走的最大序号
    pub fn acked(&self, id: &str) -> u64 {
        let Ok(inner) = self.inner.lock() else {
            return 0;
        };

        inner.acked.get(id).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(id: &str, name: &str) -> WebPeer {
        WebPeer {
            id: id.into(),
            name: name.into(),
            device: "mobile".into(),
        }
    }

    #[test]
    fn register_then_active() {
        let hub = WebHub::new();
        hub.register(peer("web-1", "活泼小鹿"));
        hub.register(peer("web-2", "安静海豚"));

        let mut ids: Vec<String> = hub.active().into_iter().map(|p| p.id).collect();
        ids.sort();

        assert_eq!(ids, vec!["web-1".to_owned(), "web-2".to_owned()]);
    }

    #[test]
    fn empty_id_is_rejected() {
        let hub = WebHub::new();
        hub.register(peer("", "无名"));
        assert!(hub.active().is_empty());
    }

    #[test]
    fn push_then_poll_advances_seq() {
        let hub = WebHub::new();
        hub.push("web-1", "m-1", "客厅台式".into(), "你好".into());
        hub.push("web-1", "m-2", "书房笔记".into(), "收到".into());

        let (next, msgs) = hub.poll("web-1", 0);

        assert_eq!(msgs.len(), 2);
        assert_eq!(next, 2);
        assert_eq!(msgs[0].id, "m-1");
        assert_eq!(msgs[1].id, "m-2");

        // 取过的不再重复给
        let (next2, fresh) = hub.poll("web-1", next);
        assert!(fresh.is_empty());
        assert_eq!(next2, 2);
    }

    #[test]
    fn poll_marks_acked() {
        let hub = WebHub::new();
        let seq = hub.push("web-1", "m-1", "客厅台式".into(), "你好".into());

        assert_eq!(hub.acked("web-1"), 0);
        hub.poll("web-1", 0);
        assert!(hub.acked("web-1") >= seq, "取走后 acked 要跟上");
        hub.poll("web-2", 0);
        assert_eq!(hub.acked("web-2"), 0);
    }

    #[test]
    fn poll_unknown_id_is_empty() {
        let hub = WebHub::new();
        let (next, msgs) = hub.poll("nope", 7);
        assert_eq!(next, 7);
        assert!(msgs.is_empty());
    }
}
