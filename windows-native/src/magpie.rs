//! Magpie local discovery and authenticated LAN access. Route selection and
//! upstream credentials stay with Magpie.
use crate::i18n::error;
use anyhow::{ensure, Context, Result};
use reqwest::{blocking::Client, redirect::Policy};
use serde::Deserialize;
use std::{env, fs, io::Read, path::PathBuf, time::Duration};

pub const AGENT: &str = "magpie-whicc";
#[derive(Deserialize)]
struct Port {
    port: u16,
}
#[derive(Deserialize)]
struct Hello {
    name: String,
}
#[derive(Deserialize)]
struct Catalog {
    data: Vec<Model>,
}
#[derive(Deserialize)]
struct Model {
    id: String,
}

fn configured_port() -> Option<u16> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".config")))?;
    let file = fs::File::open(config.join("magpie/settings.json")).ok()?;
    let settings: Port = serde_json::from_reader(file.take(4 * 1024 * 1024)).ok()?;
    (settings.port != 0).then_some(settings.port)
}
pub fn base() -> String {
    configured_port()
        .map(|port| format!("http://127.0.0.1:{port}/v1"))
        .unwrap_or_else(|| crate::Backend::Magpie.preset().base.clone())
}
// Accept the address copied from Magpie's sharing page or its OpenAI base.
// Plain HTTP is restricted to literal LAN IPs and loopback. In particular,
// do not rely on a DNS suffix to decide where a cleartext key may go.
pub fn normalize(input: &str) -> Result<String> {
    let invalid = error("error.magpie_url");
    let raw = input.trim().trim_end_matches('/');
    ensure!(
        !raw.is_empty()
            && raw.len() <= 512
            && !raw.contains(['@', '\\', '?', '#', '%'])
            && !raw.chars().any(|c| c.is_whitespace() || c.is_control()),
        invalid
    );
    let raw = if raw.contains("://") {
        raw.to_owned()
    } else {
        format!("http://{raw}")
    };
    let authority = raw.split_once("://").context(invalid)?.1;
    ensure!(
        authority
            .split_once('/')
            .is_none_or(|(h, path)| !h.is_empty() && path == "v1"),
        invalid
    );
    let mut u = reqwest::Url::parse(&raw).ok().context(invalid)?;
    ensure!(u.port() != Some(0) && allowed_transport(&u), invalid);
    u.set_path("/v1");
    Ok(u.into())
}

pub fn allowed_transport(u: &reqwest::Url) -> bool {
    let Some(host) = u.host_str() else {
        return false;
    };
    let lan = match host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(std::net::IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
        }
        Err(_) => host == "localhost",
    };
    u.scheme() == "https" || (u.scheme() == "http" && lan)
}

// ?k= signs into the admin UI. It is never a translation gateway key.
pub fn web_address(input: &str) -> Option<&str> {
    let (address, query) = input.split_once('?')?;
    query
        .split('&')
        .any(|part| part.starts_with("k="))
        .then_some(address)
}

pub fn loopback(base: &str) -> bool {
    reqwest::Url::parse(base)
        .ok()
        .is_some_and(|u| matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")))
}

pub fn validate(base: &str) -> Result<()> {
    ensure!(normalize(base)? == base, error("error.magpie_url"));
    Ok(())
}

// The public LAN API uses a gateway key. /api/hello is a local discovery
// endpoint, so never require that administrative path on a shared gateway.
pub fn authorize(
    client: &Client,
    base: &str,
    key: &str,
    request: reqwest::blocking::RequestBuilder,
) -> Result<reqwest::blocking::RequestBuilder> {
    validate(base)?;
    let token = if key.is_empty() {
        ensure!(loopback(base), error("error.magpie_key"));
        verify(client, base)?;
        AGENT
    } else {
        key
    };
    Ok(request
        .header(
            reqwest::header::USER_AGENT,
            concat!("whicc/", env!("CARGO_PKG_VERSION")),
        )
        .bearer_auth(token))
}

fn verify(client: &Client, base: &str) -> Result<()> {
    let invalid = error("error.magpie");
    let response = client
        .get(format!("{}/api/hello", base.trim_end_matches("/v1")))
        .timeout(Duration::from_secs(2))
        .send()
        .ok()
        .context(invalid)?;
    ensure!(response.status().is_success(), invalid);
    let hello: Hello = serde_json::from_reader(response.take(8192))
        .ok()
        .context(invalid)?;
    ensure!(hello.name == "magpie", invalid);
    Ok(())
}
pub fn catalog(base: &str, key: &str) -> Result<Vec<String>> {
    let invalid = error("error.magpie");
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .ok()
        .context(invalid)?;
    let response = authorize(&client, base, key, client.get(format!("{base}/models")))?
        .send()
        .ok()
        .context(invalid)?;
    ensure!(
        !matches!(response.status().as_u16(), 401 | 403),
        error("error.magpie_auth")
    );
    ensure!(response.status().is_success(), invalid);
    let list: Catalog = serde_json::from_reader(response.take(4 * 1024 * 1024))
        .ok()
        .context(invalid)?;
    let mut models: Vec<_> = list
        .data
        .into_iter()
        .map(|m| m.id)
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 256
                && id.trim() == id
                && !id.chars().any(char::is_control)
        })
        .collect();
    models.sort();
    models.dedup();
    ensure!(!models.is_empty(), error("error.magpie_empty"));
    Ok(models)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[test]
    fn browser_login_is_never_a_gateway_credential() {
        let link = "http://192.168.1.14:3430/?k=web-login-example";
        assert!(normalize(link).is_err());
        let base = normalize(web_address(link).unwrap()).unwrap();
        assert_eq!(base, "http://192.168.1.14:3430/v1");
        assert!(web_address(&base).is_none());
    }
    #[test]
    fn restrict_destination() {
        for url in [
            "http://127.0.0.1:0/v1",
            "http://127.0.0.1:3425@other.net/v1",
            "http://example.net/v1",
            "http://192.168.1.20.example.org/v1",
            "http://127.0.0.1:65536/v1",
            "http://192.168.1.20:3425/?key=secret",
            "http://192.168.1.20:3425/v1/chat/completions",
            "http://8.8.8.8:3425",
            "http://192.168.1.20:3425/../v1",
            "http://[2001:db8::1]:3425",
            "file:///v1",
        ] {
            assert!(normalize(url).is_err(), "{url}");
        }
        for address in [
            "192.168.1.20:3425",
            "http://192.168.1.20:3425/",
            "http://192.168.1.20:3425/v1/",
        ] {
            assert_eq!(normalize(address).unwrap(), "http://192.168.1.20:3425/v1");
        }
        for base in [
            "http://127.0.0.1:3425/v1",
            "http://10.1.2.3:8888/v1",
            "http://172.31.0.4:3425/v1",
            "http://[fd01::2]:3425/v1",
            "https://gateway.example/v1",
        ] {
            validate(base).unwrap();
        }
        assert!(loopback("http://127.0.0.1:3425/v1"));
        assert!(!loopback("http://192.168.1.20:3425/v1"));
    }
    #[test]
    fn shared_gateway_requires_a_bound_key_for_both_routes() {
        let base = "http://192.168.1.20:3425/v1";
        let client = Client::builder().no_proxy().build().unwrap();
        for route in ["models", "chat/completions"] {
            let request = || client.post(format!("{base}/{route}"));
            assert!(authorize(&client, base, "", request()).is_err());
            let req = authorize(&client, base, "example-gateway-key", request())
                .unwrap()
                .build()
                .unwrap();
            assert_eq!(req.headers()["authorization"], "Bearer example-gateway-key");
            assert!(req.headers()["authorization"].is_sensitive());
            assert_eq!(req.url().path(), format!("/v1/{route}"));
        }
    }
    pub(crate) fn handshake(listener: &std::net::TcpListener, path: &str, body: &str) {
        reply(listener, path, body, AGENT, 200);
    }
    fn reply(listener: &std::net::TcpListener, path: &str, body: &str, key: &str, status: u16) {
        use std::io::{BufRead, BufReader, Write};
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&stream);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut head).unwrap(), 0);
        }
        assert!(head.starts_with(&format!("GET {path} ")));
        if path == "/v1/models" {
            assert!(head
                .to_lowercase()
                .contains(&format!("authorization: bearer {key}")));
        }
        write!(stream,"HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
    }
    #[test]
    fn shared_catalog_uses_gateway_key_without_local_discovery() {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1", socket.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            reply(
                &socket,
                "/v1/models",
                r#"{"data":[{"id":"group/subtitles"}]}"#,
                "sample-key",
                200,
            );
            reply(&socket, "/v1/models", "denied", "invalid-key", 403);
        });
        assert_eq!(catalog(&base, "sample-key").unwrap(), ["group/subtitles"]);
        assert_eq!(
            catalog(&base, "invalid-key").unwrap_err().to_string(),
            error("error.magpie_auth")
        );
        server.join().unwrap();
    }
    #[test]
    fn models_and_groups() {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1", socket.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            handshake(&socket, "/api/hello", r#"{"name":"magpie"}"#);
            handshake(
                &socket,
                "/v1/models",
                r#"{"data":[{"id":"test/ABC"},{"id":"group/live"},{"id":"test/ABC"},{"id":""}]}"#,
            );
        });
        assert_eq!(catalog(&base, "").unwrap(), ["group/live", "test/ABC"]);
        server.join().unwrap();
    }
    #[test]
    fn other_local_app_is_not_a_gateway() {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1", socket.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            handshake(&socket, "/api/hello", r#"{"name":"another app"}"#)
        });
        assert!(catalog(&base, "").is_err());
        server.join().unwrap();
    }
}
