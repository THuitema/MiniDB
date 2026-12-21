use super::{
    connection::Connection,
    protocol::proto::{self, message::Payload, replicate::Operation},
};
use std::io::{self, Cursor};

fn put_message(value: Vec<u8>) -> proto::Message {
    proto::Message {
        payload: Some(Payload::Replicate(proto::Replicate {
            sequence_number: 1,
            operation: Some(Operation::Put(proto::Put {
                key: b"key".to_vec(),
                value,
            })),
        })),
    }
}

#[test]
fn send_prefixes_protobuf_payload_with_length() -> io::Result<()> {
    let message = proto::Message {
        payload: Some(Payload::Ack(proto::Ack { sequence_number: 1 })),
    };
    let mut stream = Cursor::new(Vec::new());
    Connection::new(&mut stream).send(&message)?;

    assert_eq!(stream.into_inner(), b"\x04\x00\x00\x00\x1a\x02\x08\x01");
    Ok(())
}

#[test]
fn send_receive_consecutive_messages_and_clean_eof() -> io::Result<()> {
    let messages = [
        proto::Message {
            payload: Some(Payload::Subscribe(proto::Subscribe { last_applied: 0 })),
        },
        put_message(vec![0xff; 256]),
        proto::Message {
            payload: Some(Payload::Ack(proto::Ack { sequence_number: 1 })),
        },
    ];
    let mut stream = Cursor::new(Vec::new());
    let mut sender = Connection::new(&mut stream);
    for message in &messages {
        sender.send(message)?;
    }

    stream.set_position(0);
    let mut receiver = Connection::new(stream);
    for message in messages {
        assert_eq!(receiver.receive()?, Some(message));
    }
    assert_eq!(receiver.receive()?, None);
    Ok(())
}

#[test]
fn send_rejects_oversized_message_without_writing() {
    let mut stream = Cursor::new(Vec::new());
    let mut connection = Connection::new(&mut stream);
    let message = put_message(vec![0; 16 * 1024]);

    assert_eq!(
        connection.send(&message).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert!(stream.into_inner().is_empty());
}

#[test]
fn receive_rejects_partial_header_and_payload() {
    let frame = b"\x04\x00\x00\x00\x1a\x02\x08\x01";
    for end in 1..frame.len() {
        let mut connection = Connection::new(Cursor::new(frame[..end].to_vec()));
        assert_eq!(
            connection.receive().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
}

#[test]
fn receive_rejects_oversized_length_before_reading_payload() {
    let mut connection = Connection::new(Cursor::new(u32::MAX.to_le_bytes()));
    assert_eq!(
        connection.receive().unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
}

#[test]
fn receive_rejects_malformed_protobuf() {
    let mut connection = Connection::new(Cursor::new(vec![1, 0, 0, 0, 0xff]));
    assert_eq!(
        connection.receive().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}
