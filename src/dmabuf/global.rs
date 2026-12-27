#[cfg(test)]
mod tests {
    use std::{
        os::unix::net::UnixStream,
        sync::{Arc, Mutex},
        thread,
    };

    use smithay::{
        backend::allocator::dmabuf::Dmabuf,
        delegate_dmabuf,
        reexports::wayland_server::{
            Display,
            backend::ClientData,
            protocol::wl_buffer::WlBuffer,
        },
        wayland::{
            buffer::BufferHandler,
            dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        },
    };
    use wayland_client::{
        Connection, Dispatch, QueueHandle, delegate_noop,
        globals::{GlobalListContents, registry_queue_init},
        protocol::wl_registry::WlRegistry,
    };
    use wayland_protocols::wp::linux_dmabuf::zv1::client::{
        zwp_linux_dmabuf_feedback_v1::{self, ZwpLinuxDmabufFeedbackV1},
        zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    };

    use super::super::{DmabufHost, vk::VulkanHost};

    const FEEDBACK_VERSION: u32 = 4;

    struct Server {
        state: DmabufState,
        host: DmabufHost,
    }

    impl BufferHandler for Server {
        fn buffer_destroyed(&mut self, buffer: &WlBuffer) {
            self.host.release(buffer);
        }
    }

    impl DmabufHandler for Server {
        fn dmabuf_state(&mut self) -> &mut DmabufState {
            &mut self.state
        }

        fn dmabuf_imported(
            &mut self,
            _global: &DmabufGlobal,
            dmabuf: Dmabuf,
            notifier: ImportNotifier,
        ) {
            self.host.import::<Self>(dmabuf, notifier);
        }
    }

    delegate_dmabuf!(Server);

    struct Accepted;

    impl ClientData for Accepted {}

    #[derive(Default)]
    struct Client {
        main_device: Mutex<Option<Vec<u8>>>,
        done: Mutex<bool>,
    }

    impl Dispatch<WlRegistry, GlobalListContents> for Client {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: <WlRegistry as wayland_client::Proxy>::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    delegate_noop!(Client: ignore ZwpLinuxDmabufV1);

    impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for Client {
        fn event(
            state: &mut Self,
            _: &ZwpLinuxDmabufFeedbackV1,
            event: zwp_linux_dmabuf_feedback_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                zwp_linux_dmabuf_feedback_v1::Event::MainDevice { device } => {
                    *state.main_device.lock().unwrap() = Some(device);
                }
                zwp_linux_dmabuf_feedback_v1::Event::Done => {
                    *state.done.lock().unwrap() = true;
                }
                _ => {}
            }
        }
    }

    fn bound_main_device(socket: UnixStream) -> Vec<u8> {
        let connection = Connection::from_socket(socket).expect("client connection");
        let (globals, mut queue) =
            registry_queue_init::<Client>(&connection).expect("registry roundtrip");
        let handle = queue.handle();
        let dmabuf: ZwpLinuxDmabufV1 = globals
            .bind(&handle, FEEDBACK_VERSION..=FEEDBACK_VERSION, ())
            .expect("zwp_linux_dmabuf_v1 version 4");
        let _feedback = dmabuf.get_default_feedback(&handle, ());
        let mut client = Client::default();
        while !*client.done.lock().unwrap() {
            queue.blocking_dispatch(&mut client).expect("feedback events");
        }
        client.main_device.lock().unwrap().take().expect("main_device event")
    }

    #[test]
    fn the_default_feedback_names_the_kosmickrisp_render_device() {
        let mut display = Display::<Server>::new().expect("display");
        let mut state = DmabufState::new();
        let host = DmabufHost::new::<Server>(&mut state, &display.handle())
            .expect("dmabuf host on KosmicKrisp");
        let mut server = Server { state, host };
        let expected = VulkanHost::open()
            .expect("KosmicKrisp device")
            .main_device()
            .expect("render device");
        let (client_end, server_end) = UnixStream::pair().expect("socket pair");
        display
            .handle()
            .insert_client(server_end, Arc::new(Accepted))
            .expect("client");
        let client = thread::spawn(move || bound_main_device(client_end));
        while !client.is_finished() {
            display.dispatch_clients(&mut server).expect("dispatch");
            display.flush_clients().expect("flush");
        }
        let device = client.join().expect("client thread");
        assert_eq!(device, expected.to_ne_bytes());
    }
}
