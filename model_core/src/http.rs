//! HTTP server helpers and multipart parsing (stdlib only).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, Vec<u8>, String)> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(180)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let mut header_end = None;
    loop {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 { break; }
        buf.extend_from_slice(&tmp[..n]);
        if header_end.is_none() {
            if let Some(pos) = find_subsequence(&buf, b"\r\n\r\n") {
                header_end = Some(pos + 4);
            }
        }
        if let Some(hend) = header_end {
            let headers = String::from_utf8_lossy(&buf[..hend]).to_string();
            let content_len = parse_content_length(&headers);
            if buf.len() >= hend + content_len { break; }
        }
        if buf.len() > 128 * 1024 * 1024 { break; }
    }
    let hend = header_end?;
    let headers = String::from_utf8_lossy(&buf[..hend]).to_string();
    let mut lines = headers.lines();
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let body = buf[hend..].to_vec();
    Some((method, path, body, headers))
}

pub fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let resp = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nConnection: close\r\n\r\n",
        status, content_type, body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

pub fn http_json_request_at(addr: &str, endpoint: &str, payload: &str, read_secs: u64) -> Result<String, String> {
    let mut stream = TcpStream::connect_timeout(&addr.parse().map_err(|e| format!("addr: {}", e))?, Duration::from_secs(3))
        .map_err(|e| format!("connect llama-server: {}", e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(read_secs)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        endpoint, addr, payload.as_bytes().len(), payload
    );
    stream.write_all(req.as_bytes()).map_err(|e| format!("write: {}", e))?;
    let mut resp_bytes = Vec::new();
    stream.read_to_end(&mut resp_bytes).map_err(|e| format!("read: {}", e))?;
    let resp = String::from_utf8_lossy(&resp_bytes).to_string();
    let (_headers, body) = split_http_response(&resp).ok_or_else(|| "invalid response from llama-server".to_string())?;
    Ok(body)
}

pub fn split_http_response(resp: &str) -> Option<(String, String)> {
    let pos = resp.find("\r\n\r\n")?;
    Some((resp[..pos].to_string(), resp[pos + 4..].to_string()))
}

pub fn parse_content_length(headers: &str) -> usize {
    for line in headers.lines() {
        if line.to_lowercase().starts_with("content-length:") {
            return line.split(':').nth(1).unwrap_or("0").trim().parse().unwrap_or(0);
        }
    }
    0
}

pub fn find_subsequence(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() { return None; }
    (0..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

/// Parsed multipart field (text value) or file (filename + bytes).
pub struct MultipartPart {
    pub name: String,
    pub filename: Option<String>,
    pub data: Vec<u8>,
}

pub fn parse_multipart(headers: &str, body: &[u8]) -> Result<Vec<MultipartPart>, String> {
    let boundary = headers.lines()
        .find(|l| l.to_lowercase().starts_with("content-type:"))
        .and_then(|l| l.split(';').find(|p| p.trim().to_lowercase().starts_with("boundary=")))
        .map(|p| p.split('=').nth(1).unwrap_or("").trim().trim_matches('"').to_string())
        .ok_or_else(|| "missing multipart boundary".to_string())?;
    if boundary.is_empty() { return Err("empty multipart boundary".into()); }
    let delim = format!("--{}", boundary);
    let delim_bytes = delim.as_bytes();
    let mut parts = Vec::new();
    let mut pos = 0;
    while let Some(start) = find_subsequence(&body[pos..], delim_bytes) {
        let abs = pos + start + delim_bytes.len();
        if body.get(abs..abs + 2) == Some(b"--") { break; } // closing boundary
        let after = abs + 2; // skip \r\n
        let Some(hend_rel) = find_subsequence(&body[after..], b"\r\n\r\n") else { break; };
        let hstart = after;
        let hend = after + hend_rel;
        let data_start = hend + 4;
        let Some(end_rel) = find_subsequence(&body[data_start..], delim_bytes) else { break; };
        let data_end = data_start + end_rel;
        // strip trailing \r\n before next boundary
        let data_end = if data_end >= data_start + 2 && &body[data_end - 2..data_end] == b"\r\n" {
            data_end - 2
        } else { data_end };
        let part_headers = String::from_utf8_lossy(&body[hstart..hend]).to_string();
        let disposition = part_headers.lines()
            .find(|l| l.to_lowercase().starts_with("content-disposition:"))
            .unwrap_or("");
        let name = extract_param(disposition, "name").unwrap_or_default();
        let filename = extract_param(disposition, "filename");
        parts.push(MultipartPart {
            name, filename,
            data: body[data_start..data_end].to_vec(),
        });
        pos = data_start + end_rel + delim_bytes.len();
    }
    Ok(parts)
}

fn extract_param(header: &str, key: &str) -> Option<String> {
    let needle = format!("{}=\"", key);
    let rest = header.split(&needle).nth(1)?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

// Internal Deputy administrative route. Disabled unless a dedicated secret is configured.
// Loopback only; never trusts forwarded addresses. No policy is automatically applied.
pub(crate) fn deputy_route(method: &str, path: &str, body: &[u8], headers: &str,
    loopback: bool, secret: &str) -> Option<(String, String, String)> {
    deputy_route_with_db(method,path,body,headers,loopback,secret,None)
}

pub(crate) fn deputy_route_with_db(method: &str, path: &str, body: &[u8], headers: &str,
    loopback: bool, secret: &str, db: Option<&crate::mysql::Mysql>) -> Option<(String,String,String)> {
    let response = |status: &str, body: String| (status.to_owned(), "application/json; charset=utf-8".to_owned(), body);
    let error = |status: &str, message: &str| response(status, format!(r#"{{"error":"{}"}}"#, message));
    if (method, path) == ("GET", "/deputy/settings") {
        return Some(response("200 OK", crate::deputy::settings_json(db)));
    }
    if method != "POST" || !matches!(path,"/deputy/evidence-cycle"|"/deputy/kb-cycle"|"/deputy/kb-multi-cycle"|"/deputy/settings"|"/api/deputy/admin"|"/api/deputy/admin/") { return None; }
    if !authorize_admin_loopback(headers,loopback,secret) {
        return Some(error("403 Forbidden", "Deputy authorization required"));
    }
    if body.len() > 256 * 1024 { return Some(error("400 Bad Request", "Cycle body too large")); }
    // Bound nesting before invoking the recursive stdlib JSON parser.
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for &b in body {
        if quoted {
            if escaped { escaped = false; }
            else if b == b'\\' { escaped = true; }
            else if b == b'"' { quoted = false; }
        } else {
            match b {
                b'"' => quoted = true,
                b'{' | b'[' => { depth += 1; if depth > 8 { return Some(error("400 Bad Request", "JSON nesting limit")); } }
                b'}' | b']' => { depth = depth.saturating_sub(1); }
                _ => {}
            }
        }
    }
    let Some(root) = std::str::from_utf8(body).ok().and_then(crate::json::Json::parse) else {
        return Some(error("400 Bad Request", "Invalid JSON"));
    };
    // Deputy policy settings (staff panel): partial boolean updates of the
    // seven `deputy.*` flags. Every supplied value must be a boolean and at
    // least one flag must be present; all values are validated before the
    // first write, and the response is the re-read persisted configuration.
    if path == "/deputy/settings" {
        let Some(db) = db else { return Some(error("503 Service Unavailable", "KB unavailable")); };
        let Some(settings) = root.get("settings") else {
            return Some(error("400 Bad Request", "Deputy settings object required"));
        };
        const FLAGS: [&str; 7] = ["enabled", "automatic_learning", "weight_training", "teacher_authorization_required", "kb_evidence_required", "validation_required", "approval_required"];
        let mut updates: Vec<(String, String)> = Vec::new();
        for flag in FLAGS {
            if settings.get(flag).is_some() {
                let Some(value) = settings.get_bool(flag) else {
                    return Some(error("400 Bad Request", "Deputy settings must be booleans"));
                };
                updates.push((format!("deputy.{flag}"), if value { "1".to_owned() } else { "0".to_owned() }));
            }
        }
        if updates.is_empty() { return Some(error("400 Bad Request", "No deputy settings provided")); }
        for (key, value) in &updates {
            if db.set_setting(key, value).is_err() {
                return Some(error("500 Internal Server Error", "Could not save deputy settings"));
            }
        }
        return Some(response("200 OK", crate::deputy::settings_json(Some(db))));
    }
    let Some(a) = root.get("approval") else { return Some(error("403 Forbidden", "Cycle approval required")); };
    let approval = crate::deputy::CycleApproval {
        teacher_authorized: a.get_bool("teacher_authorized") == Some(true),
        kb_evidence_verified: a.get_bool("kb_evidence_verified") == Some(true),
        validation_approved: a.get_bool("validation_approved") == Some(true),
        experiment_approved: a.get_bool("experiment_approved") == Some(true),
    };
    if !approval.is_approved() { return Some(error("403 Forbidden", "Cycle approval required")); }
    fn integer(v: &crate::json::Json) -> Option<u64> {
        v.as_f64().filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0 && *n <= 9007199254740991.0).map(|n| n as u64)
    }
    if matches!(path,"/api/deputy/admin"|"/api/deputy/admin/") {
        if matches!(root.get_str("action"),Some("skill_lifecycle"|"skill_feedback")){
            let Some(db)=db else{return Some(error("503 Service Unavailable","KB unavailable"));};
            return Some(match crate::deputy::run_skill_admin(db,&approval,&root){
                Ok(json)=>response("200 OK",json),
                Err(_)=>error("400 Bad Request","Skill action rejected or report unavailable"),
            });
        }
        if root.get_str("action")!=Some("synthesize_typed") { return Some(error("400 Bad Request","Unknown deputy action")); }
        if root.get_bool("approved")!=Some(true) { return Some(error("403 Forbidden","Explicit synthesis approval required")); }
        let parsed=(|| {
            let threshold=match root.get("threshold_ppm") {
                Some(v)=>u32::try_from(integer(v)?).ok()?,
                None=>900000,
            };
            if !(1..=1000000).contains(&threshold) { return None; }
            let selections=if let Some(items)=root.get("selections") {
                if root.get("book_id").is_some() || root.get("approval_id").is_some() { return None; }
                let items=items.as_array()?;
                if items.is_empty() || items.len()>1024 { return None; }
                items.iter().map(|v|Some((v.get_str("book_id")?,v.get_str("approval_id")?))).collect::<Option<Vec<_>>>()?
            } else { vec![(root.get_str("book_id")?,root.get_str("approval_id")?)] };
            crate::deputy::validate_kb_selections(&selections).ok()?;
            Some((threshold,selections))
        })();
        let Some((threshold,selections))=parsed else { return Some(error("400 Bad Request","Invalid synthesis fields")); };
        let Some(db)=db else { return Some(error("503 Service Unavailable","KB unavailable")); };
        return Some(match crate::deputy::run_typed_synthesis_cycle(db,&approval,&selections,threshold) {
            Ok(json)=>response("200 OK",json),
            Err(_)=>error("400 Bad Request","Typed synthesis rejected or unavailable"),
        });
    }
    if path == "/deputy/kb-multi-cycle" {
        let parsed = (|| {
            let generation = integer(root.get("expected_generation")?)?;
            let limit = usize::try_from(integer(root.get("limit")?)?).ok()?;
            let items = root.get_array("selections")?;
            if items.is_empty() || items.len()>1024 { return None; }
            let selections = items.iter().map(|v| Some((v.get_str("book_id")?,v.get_str("approval_id")?)))
                .collect::<Option<Vec<_>>>()?;
            crate::deputy::validate_kb_selections(&selections).ok()?;
            Some((generation,limit,selections))
        })();
        let Some((generation,limit,selections)) = parsed else {
            return Some(error("400 Bad Request","Invalid multi-book cycle fields"));
        };
        let Some(db) = db else { return Some(error("503 Service Unavailable","KB unavailable")); };
        return Some(match crate::deputy::run_kb_multi_cycle(db,&approval,generation,&selections,limit) {
            Ok(r) => response("200 OK",r.to_json()),
            Err(_) => error("400 Bad Request","KB batch rejected or unavailable"),
        });
    }
    if path == "/deputy/kb-cycle" {
        let parsed = (|| Some((integer(root.get("expected_generation")?)?,
            usize::try_from(integer(root.get("limit")?)?).ok()?,
            root.get_str("book_id")?,root.get_str("approval_id")?)))();
        let Some((generation,limit,book,approval_id)) = parsed else {
            return Some(error("400 Bad Request","Invalid KB cycle fields"));
        };
        let Some(db) = db else { return Some(error("503 Service Unavailable","KB unavailable")); };
        return Some(match crate::deputy::run_kb_cycle(db,&approval,generation,book,approval_id,limit) {
            Ok(r) => response("200 OK",r.to_json()),
            Err(_) => error("400 Bad Request","KB cycle rejected or unavailable"),
        });
    }
    let parsed = (|| {
        let generation = integer(root.get("expected_generation")?)?;
        let limit = usize::try_from(integer(root.get("limit")?)?).ok()?;
        let names = root.get_array("names")?.iter().map(|v| v.as_str()).collect::<Option<Vec<_>>>()?;
        let relations = root.get_array("relations")?.iter().map(|v| {
            let pair = v.as_array()?;
            if pair.len() != 2 { return None; }
            Some((pair[0].as_str()?, pair[1].as_str()?))
        }).collect::<Option<Vec<_>>>()?;
        let roots = root.get_array("roots")?.iter().map(|v| usize::try_from(integer(v)?).ok()).collect::<Option<Vec<_>>>()?;
        Some((generation, limit, names, relations, roots))
    })();
    let Some((generation, limit, names, relations, roots)) = parsed else {
        return Some(error("400 Bad Request", "Invalid cycle fields"));
    };
    Some(match crate::deputy::run_governed_evidence_cycle(&approval, generation, &names, &relations, &roots, limit) {
        Ok(r) => response("200 OK", r.to_json()),
        Err(_) => error("400 Bad Request", "Cycle failed or snapshot generation stale"),
    })
}

fn authorize_admin_loopback(headers: &str, loopback: bool, secret: &str) -> bool {
    let mut auth = headers.lines().skip(1).filter_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case("authorization").then_some(value.trim())
    });
    let token = auth.next().and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    let matches = token.len() == secret.len() && token.bytes().zip(secret.bytes())
        .fold(0u8, |diff, (a,b)| diff | (a ^ b)) == 0;
    loopback && secret.len() >= 32 && matches && auth.next().is_none()
}
