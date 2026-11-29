//! UDP socket setup.

use std::io;
#[cfg(target_os = "linux")]
use std::io::IoSlice;
use std::net::SocketAddr;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;

#[cfg(target_os = "linux")]
use nix::errno::Errno;
#[cfg(target_os = "linux")]
use nix::sys::socket::{ControlMessage, MsgFlags, MultiHeaders, SockaddrStorage, sendmmsg};
use socket2::{Domain, Protocol, Socket, Type};
use str0m::net::DatagramSend;
use tokio::net::UdpSocket;

/// Media sockets see bursts (keyframes fanned out to a whole room); the
/// kernel default of ~200 KB drops datagrams under load.
pub const DEFAULT_UDP_BUFFER_BYTES: usize = 4 * 1024 * 1024;

/// Binds a non-blocking UDP socket with enlarged send and receive buffers.
///
/// Linux caps buffer sizes at `net.core.rmem_max` / `wmem_max`; a smaller
/// effective size is logged rather than treated as an error.
pub fn bind_udp(addr: SocketAddr, buffer_bytes: usize) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::for_address(addr), Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_recv_buffer_size(buffer_bytes)?;
    socket.set_send_buffer_size(buffer_bytes)?;
    socket.set_nonblocking(true)?;
    socket.bind(&addr.into())?;

    // Linux reports double the requested size (bookkeeping overhead included).
    let effective = socket.recv_buffer_size()?;
    if effective < buffer_bytes {
        tracing::warn!(
            %addr,
            requested = buffer_bytes,
            effective,
            "UDP receive buffer capped by the kernel; raise net.core.rmem_max"
        );
    }
    UdpSocket::from_std(socket.into())
}

/// Outgoing datagrams collected during one engine pass and sent with
/// `sendmmsg`, one syscall per batch instead of one per packet.
pub struct SendBatch {
    packets: Vec<(SocketAddr, DatagramSend)>,
    capacity: usize,
}

/// What a flush did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Flushed {
    pub sent: usize,
    /// Dropped because the kernel send buffer was full or the send failed.
    pub dropped: usize,
    pub syscalls: usize,
}

impl SendBatch {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            packets: Vec::with_capacity(capacity),
            capacity,
        }
    }

    pub fn push(&mut self, destination: SocketAddr, contents: DatagramSend) {
        self.packets.push((destination, contents));
    }

    pub fn is_full(&self) -> bool {
        self.packets.len() >= self.capacity
    }

    /// Sends everything queued without blocking. UDP semantics: whatever the
    /// kernel won't take right now is dropped and counted.
    #[cfg(target_os = "linux")]
    pub fn flush(&mut self, socket: &UdpSocket) -> Flushed {
        let mut flushed = Flushed::default();
        let mut start = 0;
        while start < self.packets.len() {
            let chunk = &self.packets[start..];
            let slices: Vec<[IoSlice<'_>; 1]> = chunk
                .iter()
                .map(|(_, contents)| [IoSlice::new(contents)])
                .collect();
            let addresses: Vec<Option<SockaddrStorage>> = chunk
                .iter()
                .map(|(destination, _)| Some(SockaddrStorage::from(*destination)))
                .collect();
            let mut headers = MultiHeaders::<SockaddrStorage>::preallocate(chunk.len(), None);
            flushed.syscalls += 1;
            let no_control: &[ControlMessage<'_>] = &[];
            match sendmmsg(
                socket.as_raw_fd(),
                &mut headers,
                &slices,
                &addresses,
                no_control,
                MsgFlags::MSG_DONTWAIT,
            ) {
                Ok(results) => {
                    let sent = results.count();
                    if sent == 0 {
                        break;
                    }
                    start += sent;
                }
                Err(Errno::EINTR) => {}
                Err(_) => break,
            }
        }
        flushed.sent = start;
        flushed.dropped = self.packets.len() - start;
        self.packets.clear();
        flushed
    }

    /// Portable fallback for non-Linux targets (dev machines only --
    /// production always deploys on Linux): one `try_send_to` per packet
    /// instead of one `sendmmsg` syscall per batch. Same UDP semantics:
    /// whatever the kernel won't take right now is dropped and counted.
    #[cfg(not(target_os = "linux"))]
    pub fn flush(&mut self, socket: &UdpSocket) -> Flushed {
        let mut flushed = Flushed::default();
        for (destination, contents) in self.packets.drain(..) {
            flushed.syscalls += 1;
            match socket.try_send_to(&contents, destination) {
                Ok(_) => flushed.sent += 1,
                Err(_) => flushed.dropped += 1,
            }
        }
        flushed
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::*;

    #[tokio::test]
    async fn binds_with_requested_buffers() {
        let socket = bind_udp(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            256 * 1024,
        )
        .expect("bind");
        let addr = socket.local_addr().expect("addr");
        assert_ne!(addr.port(), 0);

        let peer = bind_udp(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            256 * 1024,
        )
        .expect("bind peer");
        peer.send_to(b"ping", addr).await.expect("send");
        let mut buf = [0_u8; 8];
        let (len, _) = socket.recv_from(&mut buf).await.expect("recv");
        assert_eq!(&buf[..len], b"ping");
    }

    #[tokio::test]
    async fn flushes_a_batch_to_several_destinations_in_one_call() {
        let localhost = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let sender = bind_udp(localhost, 256 * 1024).expect("sender");
        let receivers: Vec<_> = (0..3)
            .map(|_| bind_udp(localhost, 256 * 1024).expect("receiver"))
            .collect();

        let mut batch = SendBatch::with_capacity(8);
        for (index, receiver) in receivers.iter().enumerate() {
            let destination = receiver.local_addr().expect("addr");
            batch.push(destination, vec![b'a' + index as u8; 4].into());
        }
        assert!(!batch.is_full());

        let flushed = batch.flush(&sender);
        assert_eq!(
            flushed,
            Flushed {
                sent: 3,
                dropped: 0,
                syscalls: 1
            }
        );
        for (index, receiver) in receivers.iter().enumerate() {
            let mut buf = [0_u8; 8];
            let (len, _) = receiver.recv_from(&mut buf).await.expect("recv");
            assert_eq!(&buf[..len], &[b'a' + index as u8; 4]);
        }
        assert_eq!(batch.flush(&sender), Flushed::default());
    }
}
