//! Files from the web, all of them from a server on this machine.
#![cfg(not(target_family = "wasm"))]

use paseo_network::{LoadError, load};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// Gives these answers, one to each connection, and tells what it was asked.
async fn server(answers: Vec<String>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let place = listener.local_addr().unwrap().to_string();
    let asked = tokio::spawn(async move {
        let mut asked = Vec::new();
        for answer in answers {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            stream.write_all(answer.as_bytes()).await.unwrap();
            asked.push(String::from_utf8(request).unwrap());
        }
        asked
    });
    (place, asked)
}

fn answer(status: &str, body: &str) -> String {
    let length = body.len();
    format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\r\n{body}")
}

fn redirect(to: &str) -> String {
    format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n")
}

#[tokio::test]
async fn a_file_is_asked_for_without_telling_more_than_needed() {
    let (place, asked) = server(vec![answer("200 OK", "picture")]).await;
    let loaded = load(&format!("HTTP://{place}/a%20b.png?size=2#part")).await;
    assert_eq!(loaded.unwrap(), b"picture");
    let asked = &asked.await.unwrap()[0];
    let mut lines: Vec<_> = asked.trim_end().lines().collect();
    assert_eq!(lines.remove(0), "GET /a%20b.png?size=2 HTTP/1.1");
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        lines,
        [
            format!("host: {place}"),
            format!("user-agent: Paseo/{version}"),
            "accept: image/*,*/*;q=0.8".into(),
        ]
    );
}

#[tokio::test]
async fn a_file_in_pieces_is_put_together() {
    let pieces =
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\npic\r\n4\r\nture\r\n0\r\n\r\n";
    let (place, _) = server(vec![pieces.into()]).await;
    let loaded = load(&format!("http://{place}/")).await;
    assert_eq!(loaded.unwrap(), b"picture");
}

#[tokio::test]
async fn a_page_that_says_it_is_an_error_can_still_be_a_picture() {
    let (place, _) = server(vec![answer("404 Not Found", "picture")]).await;
    let loaded = load(&format!("http://{place}/")).await;
    assert_eq!(loaded.unwrap(), b"picture");
}

#[tokio::test]
async fn it_goes_where_the_server_sends_it() {
    let (place, asked) = server(vec![redirect("../b.png"), answer("200 OK", "b")]).await;
    let loaded = load(&format!("http://{place}/one/a.png")).await;
    assert_eq!(loaded.unwrap(), b"b");
    assert!(asked.await.unwrap()[1].starts_with("GET /b.png HTTP/1.1"));
}

#[tokio::test]
async fn it_does_not_go_round_for_ever() {
    let (place, _) = server(vec![redirect("/"); 21]).await;
    let loaded = load(&format!("http://{place}/")).await;
    assert_eq!(loaded, Err(LoadError::Redirects));
}

#[tokio::test]
async fn it_leaves_the_web_for_nothing_else() {
    let (place, _) = server(vec![redirect("file:///etc/hostname")]).await;
    for address in [
        format!("http://{place}/"),
        "file:///etc/hostname".into(),
        "http://name:word@127.0.0.1:1/".into(),
        "a.png".into(),
    ] {
        assert_eq!(load(&address).await, Err(LoadError::Address), "{address}");
    }
}

#[tokio::test]
async fn half_a_file_is_none() {
    let half = "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\npic";
    let (place, _) = server(vec![half.into()]).await;
    let loaded = load(&format!("http://{place}/")).await;
    assert!(matches!(loaded, Err(LoadError::Failed(_))), "{loaded:?}");
}
