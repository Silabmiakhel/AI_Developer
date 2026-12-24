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
    pub content_type: Option<String>,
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
        let content_type = part_headers.lines()
            .find(|l| l.to_lowercase().starts_with("content-type:"))
            .map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string());
        parts.push(MultipartPart {
            name, filename, content_type,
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
