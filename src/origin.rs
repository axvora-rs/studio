//! Loopback Host / Origin checks (DNS-rebinding and CSRF defence).

use std::net::IpAddr;

/// True only for literal loopback names/IPs; never resolves DNS.
pub fn is_loopback_hostname(hostname: Option<&str>) -> bool {
    let Some(hostname) = hostname else {
        return false;
    };
    if hostname == "localhost" || hostname == "localhost." {
        return true;
    }
    let trimmed = hostname.trim_matches(|c| c == '[' || c == ']');
    trimmed
        .parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// Validate Host (DNS-rebinding defence) and, when present, Origin (CSRF).
pub fn check_request_origin(
    host_header: Option<&str>,
    origin_header: Option<&str>,
) -> Option<String> {
    let Some(host_header) = host_header.filter(|h| !h.is_empty()) else {
        return Some("Missing Host header.".to_owned());
    };

    let (hostname, host_port) = match parse_host_header(host_header) {
        Ok(parts) => parts,
        Err(_) => return Some("Malformed Host header.".to_owned()),
    };

    if !is_loopback_hostname(Some(&hostname)) {
        return Some(format!(
            "Unexpected Host header: {host_header:?}. Only loopback hosts are accepted."
        ));
    }

    let origin_header = origin_header?;

    let Ok(origin) = url::Url::parse(origin_header) else {
        return Some("Malformed Origin header.".to_owned());
    };

    if origin.scheme() != "http" || !is_loopback_hostname(origin.host_str()) {
        return Some(
            "Cross-origin request rejected: Origin must be this loopback workbench.".to_owned(),
        );
    }

    let origin_host = origin.host_str().unwrap_or_default();
    let origin_port = origin.port_or_known_default();
    if origin_host != hostname || origin_port != host_port {
        return Some("Cross-origin request rejected: Origin does not match Host.".to_owned());
    }
    None
}

fn parse_host_header(host_header: &str) -> Result<(String, Option<u16>), ()> {
    // urlsplit("//" + host) equivalent: handle [IPv6]:port and host:port.
    let authority = format!("http://{host_header}");
    let url = url::Url::parse(&authority).map_err(|_| ())?;
    let hostname = url.host_str().ok_or(())?.to_owned();
    let port = url.port();
    Ok((hostname, port))
}

/// Whether a bind address is loopback (may resolve DNS for hostnames).
pub fn is_loopback_bind(bind: &str) -> bool {
    if bind == "localhost" || bind == "localhost." {
        return true;
    }
    if let Ok(ip) = bind.parse::<IpAddr>() {
        return ip.is_loopback();
    }
    // Best-effort DNS resolution for non-literal binds (matches Python).
    use std::net::ToSocketAddrs;
    let with_port = if bind.contains(':') && !bind.starts_with('[') {
        bind.to_owned()
    } else {
        format!("{bind}:0")
    };
    match with_port.to_socket_addrs() {
        Ok(mut iter) => iter.next().is_some_and(|addr| addr.ip().is_loopback()),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_hosts_accepted() {
        for host in ["127.0.0.1:8765", "localhost:8765", "[::1]:8765"] {
            assert!(check_request_origin(Some(host), None).is_none(), "{host}");
        }
    }

    #[test]
    fn foreign_or_missing_host_rejected() {
        for host in [Some("attacker.example:8765"), Some("10.0.0.1:8765"), None] {
            assert!(check_request_origin(host, None).is_some(), "{host:?}");
        }
    }

    #[test]
    fn origin_must_match_host() {
        assert!(
            check_request_origin(Some("127.0.0.1:8765"), Some("http://127.0.0.1:8765")).is_none()
        );
        assert!(
            check_request_origin(Some("127.0.0.1:8765"), Some("http://attacker.example")).is_some()
        );
        assert!(
            check_request_origin(Some("127.0.0.1:8765"), Some("http://127.0.0.1:9999")).is_some()
        );
        assert!(
            check_request_origin(Some("127.0.0.1:8765"), Some("https://127.0.0.1:8765")).is_some()
        );
    }
}
