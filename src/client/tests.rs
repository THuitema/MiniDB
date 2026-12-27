use super::*;
use std::net::TcpListener;
use std::thread;

fn mock_server(
    expected_request: Message,
    response: Option<Message>,
) -> io::Result<(Client, thread::JoinHandle<io::Result<()>>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;

    let server = thread::spawn(move || -> io::Result<()> {
        let (stream, _) = listener.accept()?;
        let mut connection = Connection::new(stream);

        let request = connection.receive()?.unwrap();
        assert_eq!(request, expected_request);

        if let Some(response) = response {
            connection.send(&response)?;
        }

        Ok(())
    });

    Ok((Client::new(addr), server))
}

#[test]
fn get_decodes_value() -> io::Result<()> {
    let (client, server) = mock_server(
        Message::request_get(b"name".to_vec()),
        Some(Message::response_value(b"Thomas".to_vec())),
    )?;

    let value = client.get("name")?;
    assert_eq!(value, Some(b"Thomas".to_vec()));

    server.join().unwrap()?;
    Ok(())
}

#[test]
fn get_decodes_not_found() -> io::Result<()> {
    let (client, server) = mock_server(
        Message::request_get(b"name".to_vec()),
        Some(Message::response_not_found()),
    )?;

    let value = client.get("name")?;
    assert_eq!(value, None);

    server.join().unwrap()?;
    Ok(())
}

#[test]
fn put_decodes_success() -> io::Result<()> {
    let (client, server) = mock_server(
        Message::request_put(b"k".to_vec(), b"v".to_vec()),
        Some(Message::response_success()),
    )?;

    assert!(client.put("k", "v").is_ok());
    server.join().unwrap()?;
    Ok(())
}

#[test]
fn delete_decodes_previous_value() -> io::Result<()> {
    let (client, server) = mock_server(
        Message::request_delete(b"k".to_vec()),
        Some(Message::response_value(b"v".to_vec())),
    )?;

    let value = client.delete("k")?;
    assert_eq!(value, Some(b"v".to_vec()));

    server.join().unwrap()?;
    Ok(())
}

#[test]
fn server_error_is_propagated() -> io::Result<()> {
    let (client, server) = mock_server(
        Message::request_get(b"k".to_vec()),
        Some(Message::response_error("Internal server error".to_string())),
    )?;

    let err = client.get("k").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Other);
    assert_eq!(err.to_string(), "Internal server error".to_string());

    server.join().unwrap()?;
    Ok(())
}

#[test]
fn unexpected_response_is_rejected() -> io::Result<()> {
    let (client, server) = mock_server(
        Message::request_get(b"k".to_vec()),
        Some(Message::response_success()),
    )?;

    let err = client.get("k").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert_eq!(err.to_string(), "Unexpected response to Get".to_string());

    server.join().unwrap()?;
    Ok(())
}

#[test]
fn server_disconnect_before_response() -> io::Result<()> {
    let (client, server) = mock_server(Message::request_get(b"k".to_vec()), None)?;

    let err = client.get("k").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    assert_eq!(
        err.to_string(),
        "Server disconnected before responding".to_string()
    );

    server.join().unwrap()?;
    Ok(())
}
