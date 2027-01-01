//! One bounded request per connection. No cookies, multipart data, directory
//! traversal, CORS, proxy URL inference or forwarding of terminal bytes.
use super::*;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};
pub(super) struct Listener {
    pub address: SocketAddr,
    stop: Arc<AtomicBool>,
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(100));
    }
}
pub(super) fn listen(addr: SocketAddr, access: Arc<Mutex<Access>>, tx: Sender) -> Result<Listener> {
    ensure!(
        addr.ip().is_loopback(),
        "远程访问只接受本机回环地址。跨设备请使用 HTTPS 反向代理"
    );
    let socket = TcpListener::bind(addr).context("远程访问端口不可用")?;
    let address = socket.local_addr()?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let origin = std::env::var("STARS_PUBLIC_ORIGIN")
        .ok()
        .map(|s| s.trim_end_matches('/').to_owned());
    if let Some(o) = &origin {
        ensure!(
            o.starts_with("https://") && !o[8..].contains(['/', '?', '#', '@']) && o.len() > 8,
            "STARS_PUBLIC_ORIGIN 需要 HTTPS 源地址"
        )
    }
    let (push, pull) = async_channel::bounded::<TcpStream>(16);
    for _ in 0..6 {
        let (queue, access, tx, origin) =
            (pull.clone(), access.clone(), tx.clone(), origin.clone());
        thread::spawn(move || {
            while let Ok(mut s) = queue.recv_blocking() {
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
                let resp = handle(&mut s, address, origin.as_deref(), &access, &tx)
                    .unwrap_or_else(|_| Response::error("400 Bad Request", "请求无效"));
                let _ = resp.write(&mut s);
            }
        });
    }
    thread::spawn(move || {
        for conn in socket.incoming() {
            if flag.load(Ordering::Acquire) {
                break;
            }
            if let Ok(s) = conn {
                let _ = push.try_send(s);
            } else {
                thread::sleep(Duration::from_millis(200));
            }
        }
    });
    Ok(Listener { address, stop })
}
struct Response {
    status: &'static str,
    mime: &'static str,
    body: std::borrow::Cow<'static, [u8]>,
}
impl Response {
    fn json(data: Value) -> Self {
        Self {
            status: "200 OK",
            mime: "application/json; charset=utf-8",
            body: data.to_string().into_bytes().into(),
        }
    }
    fn error(status: &'static str, msg: &str) -> Self {
        Self {
            status,
            ..Self::json(json!({"error":msg}))
        }
    }
    fn write(self, s: &mut TcpStream) -> Result<()> {
        write!(
            s,
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: frame-ancestors 'none'; base-uri 'none'\r\n\r\n",
            self.status,
            self.mime,
            self.body.len()
        )?;
        s.write_all(&self.body)?;
        Ok(())
    }
}
fn asset(path: &str) -> Response {
    if let Some(icon) = path
        .strip_prefix('/')
        .and_then(crate::agents::icons::by_path)
    {
        return Response {
            status: "200 OK",
            mime: if icon.path.ends_with(".svg") {
                "image/svg+xml"
            } else {
                "image/png"
            },
            body: std::borrow::Cow::Borrowed(icon.bytes),
        };
    }
    if let Some(bytes) = path.strip_prefix('/').and_then(crate::languages::flag) {
        return Response {
            status: "200 OK",
            mime: "image/svg+xml",
            body: std::borrow::Cow::Borrowed(bytes),
        };
    }
    macro_rules! file {
        ($f:literal,$kind:literal) => {
            Response {
                status: "200 OK",
                mime: $kind,
                body: std::borrow::Cow::Borrowed(include_bytes!(concat!("../../mobile/web/", $f))),
            }
        };
    }
    match path {
        "/" | "/index.html" => file!("index.html", "text/html; charset=utf-8"),
        "/app.js" => file!("app.js", "text/javascript; charset=utf-8"),
        "/i18n.js" => file!("i18n.js", "text/javascript; charset=utf-8"),
        "/sw.js" => file!("sw.js", "text/javascript; charset=utf-8"),
        "/style.css" => file!("style.css", "text/css; charset=utf-8"),
        "/icon.svg" => file!("icon.svg", "image/svg+xml"),
        "/icon-192.png" => file!("icon-192.png", "image/png"),
        "/icon-512.png" => file!("icon-512.png", "image/png"),
        "/manifest.webmanifest" => file!("manifest.webmanifest", "application/manifest+json"),
        _ => Response::error("404 Not Found", "未知资源"),
    }
}
fn handle(
    s: &mut TcpStream,
    addr: SocketAddr,
    public: Option<&str>,
    access: &Mutex<Access>,
    tx: &Sender,
) -> Result<Response> {
    let mut buf = [0; 16384];
    let mut used = 0;
    let start = Instant::now();
    loop {
        let n = s.read(&mut buf[used..])?;
        ensure!(
            n > 0 && start.elapsed() < Duration::from_secs(6),
            "请求头超限"
        );
        used += n;
        if buf[..used].windows(4).any(|x| x == b"\r\n\r\n") {
            break;
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut req = httparse::Request::new(&mut headers);
    let httparse::Status::Complete(offset) = req.parse(&buf[..used])? else {
        bail!("无效请求")
    };
    let header = |key: &str| -> Result<Option<&str>> {
        let mut values = req
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(key));
        let v = values
            .next()
            .map(|h| std::str::from_utf8(h.value))
            .transpose()?;
        ensure!(values.next().is_none(), "重复请求头");
        Ok(v)
    };
    let host = header("host")?.unwrap_or_default();
    let local = host == addr.to_string() || host == format!("localhost:{}", addr.port());
    let valid_host = local || public.is_some_and(|p| p[8..].eq_ignore_ascii_case(host));
    let valid_origin = header("origin")?
        .is_none_or(|o| Some(o) == public || (local && o == format!("http://{host}")));
    if !valid_host || !valid_origin || header("sec-fetch-site")? == Some("cross-site") {
        return Ok(Response::error(
            "403 Forbidden",
            "请使用已配置的主机和同源客户端",
        ));
    }
    ensure!(header("transfer-encoding")?.is_none(), "仅支持定长请求");
    let path = req.path.context("需要路径")?;
    match (req.method, path) {
        (Some("GET"), "/api/state") => {}
        (Some("GET"), _) => return Ok(asset(path)),
        (Some("POST"), "/api/pair" | "/api/action") => {
            ensure!(
                header("content-type")?
                    .is_some_and(|t| t.split(';').next() == Some("application/json")),
                "需要 JSON"
            );
        }
        _ => return Ok(Response::error("404 Not Found", "未知路径")),
    }
    let len: usize = header("content-length")?.unwrap_or("0").parse()?;
    ensure!(len <= 65536 && used - offset <= len, "请求过长");
    let mut body = vec![0; len];
    body[..used - offset].copy_from_slice(&buf[offset..used]);
    let mut read = used - offset;
    while read < len {
        let n = s.read(&mut body[read..])?;
        ensure!(
            n > 0 && start.elapsed() < Duration::from_secs(10),
            "读取超时"
        );
        read += n;
    }
    let data: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body)?
    };
    let db = Store::open()?;
    if path == "/api/pair" {
        let code = data["code"].as_str().context("需要配对码")?;
        let name = data["name"].as_str().unwrap_or("Stars Mobile");
        let token = access.lock().unwrap().exchange(&db, code, name);
        return Ok(match token {
            Ok(token) => Response::json(json!({"host":api::hostname(),"token":token})),
            Err(_) => Response::error("403 Forbidden", "配对失败，请检查设备名称并重新获取配对码"),
        });
    }
    let bearer = header("authorization")?
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or_default();
    let auth = access.lock().unwrap().authorize(&db, bearer);
    let Ok(device) = auth else {
        return Ok(Response::error("401 Unauthorized", "请重新配对"));
    };
    let res = if path == "/api/state" {
        api::state(&db, tx).and_then(|mut state| {
            push::describe(&db, device, &mut state)?;
            Ok(state)
        })
    } else if matches!(data["action"].as_str(), Some("subscribe" | "unsubscribe")) {
        push::configure(&db, device, &data)
    } else if data["action"] == "unpair" {
        let mut guard = access.lock().unwrap();
        db.0.execute("DELETE FROM paired_client WHERE id=?1", [device])?;
        guard.changed = true;
        Ok(json!({"ok":true,"message":"已解除配对"}))
    } else {
        api::action(&db, tx, &data)
    };
    Ok(match res {
        Ok(v) => Response::json(v),
        Err(e) => Response::error("409 Conflict", &summary(&e.to_string())),
    })
}

#[cfg(test)]
mod icon_tests {
    use super::asset;

    #[test]
    fn serves_only_registered_product_artwork() {
        for icon in crate::agents::icons::ICONS {
            let response = asset(&format!("/{}", icon.path));
            assert_eq!(response.status, "200 OK");
            assert_eq!(response.body.as_ref(), icon.bytes);
            let mime = if icon.bytes.starts_with(b"<svg") {
                "image/svg+xml"
            } else {
                "image/png"
            };
            assert_eq!(response.mime, mime);
        }
        for lang in crate::languages::LANGUAGES {
            let response = asset(&format!("/{}", lang.flag));
            assert_eq!(response.status, "200 OK");
            assert_eq!(response.mime, "image/svg+xml");
            assert_eq!(response.body.as_ref(), lang.bytes);
        }
        for path in [
            "/flags/unknown.svg",
            "/flags/../app.js",
            "/agents/unknown.svg",
            "/agents/../app.js",
            "/agents/shell.png",
            "/agents/pi.png",
        ] {
            assert_eq!(asset(path).status, "404 Not Found");
        }
    }
}
