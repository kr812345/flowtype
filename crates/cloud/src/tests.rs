use super::{client, parse_output, polish, request};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

#[test]
fn disabled_polish_returns_the_transcript_unchanged() {
    assert_eq!(polish(false, "kal 3 baje", "prompt").unwrap(), "kal 3 baje");
    assert_eq!(polish(true, "   ", "prompt").unwrap(), "   ");
}

#[test]
fn an_unknown_style_never_leaves_the_machine() {
    assert!(polish(true, "hello", "secret-context").is_err());
}

#[test]
fn only_a_completed_transcript_is_accepted() {
    let body = br#"{"status":"completed","error":null,"output":[
        {"type":"reasoning","status":"completed"},
        {"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":" Keep Friday at 3. "}]}
    ]}"#;
    assert_eq!(parse_output(body).as_deref(), Some("Keep Friday at 3."));
    assert!(parse_output(br#"{"status":"incomplete","error":null,"output":[]}"#).is_none());
    assert!(parse_output(br#"{"status":"completed","error":null,"output":[{"type":"function_call"}]}"#).is_none());
}

#[test]
fn the_request_sends_text_and_style_only() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buf = [0u8; 2048];
        let size = stream.read(&mut buf).unwrap();
        request.extend_from_slice(&buf[..size]);
        let body = br#"{"status":"completed","error":null,"output":[{"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":"Edited."}]}]}"#;
        let header = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        stream.write_all(header.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
        String::from_utf8_lossy(&request).to_string()
    });
    let http = client(false, Duration::from_secs(2)).unwrap();
    let text = request(&http, &format!("http://{address}/v1/responses"), Duration::from_secs(2), "test-key", "raw transcript", "prompt: clarify").unwrap();
    let seen = server.join().unwrap();
    assert_eq!(text, "Edited.");
    assert!(seen.contains("\"input\":\"raw transcript\""));
    assert!(seen.contains("prompt: clarify"));
    assert!(!seen.contains("Cursor"));
    assert!(seen.contains("Bearer test-key"));
}
