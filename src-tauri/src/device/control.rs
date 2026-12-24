//! The few calls of the Android emulator's own control service that the app needs, written down from
//! `emulator_controller.proto` in the Android SDK. Android Studio shows a device the same way.

use std::time::Duration;

use prost::Message;
use tonic::client::Grpc;
use tonic::codegen::http::uri::PathAndQuery;
use tonic::metadata::{Ascii, MetadataValue};
use tonic::transport::{Channel, Endpoint};
use tonic::{Request, Status, Streaming};
use tonic_prost::ProstCodec;

/// A frame of a large tablet, not compressed, is 16 MB.
const MOST_BYTES: usize = 32 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, PartialEq, Message)]
pub struct Empty {}

#[derive(Clone, PartialEq, Message)]
pub struct ImageFormat {
    /// `PNG`, `RGBA` or `RGB`.
    #[prost(int32, tag = "1")]
    pub format: i32,
    /// The most that the picture may measure. It keeps its shape. 0 is the device's own size.
    #[prost(uint32, tag = "3")]
    pub width: u32,
    #[prost(uint32, tag = "4")]
    pub height: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct Image {
    #[prost(message, optional, tag = "1")]
    pub format: Option<ImageFormat>,
    #[prost(bytes = "vec", tag = "4")]
    pub image: Vec<u8>,
    #[prost(uint32, tag = "5")]
    pub seq: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct Touch {
    /// In pixels of the device.
    #[prost(int32, tag = "1")]
    pub x: i32,
    #[prost(int32, tag = "2")]
    pub y: i32,
    #[prost(int32, tag = "3")]
    pub identifier: i32,
    /// 0 lifts the finger.
    #[prost(int32, tag = "4")]
    pub pressure: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct TouchEvent {
    #[prost(message, repeated, tag = "1")]
    pub touches: Vec<Touch>,
}

#[derive(Clone, PartialEq, Message)]
pub struct KeyboardEvent {
    #[prost(int32, tag = "2")]
    pub event_type: i32,
    /// As in the browser's `KeyboardEvent.key`.
    #[prost(string, tag = "4")]
    pub key: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ClipData {
    #[prost(string, tag = "1")]
    pub text: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct EmulatorStatus {
    #[prost(bool, tag = "3")]
    pub booted: bool,
}

/// The device reads the clipboard a moment after the key.
const PASTING: Duration = Duration::from_millis(80);
/// Down and up at once.
const KEYPRESS: i32 = 2;

#[derive(Clone)]
pub struct Control {
    channel: Channel,
    token: MetadataValue<Ascii>,
}

impl Control {
    pub async fn connect(port: u16, token: &str) -> Result<Self, String> {
        let endpoint = Endpoint::from_shared(format!("http://127.0.0.1:{port}"))
            .map_err(|err| err.to_string())?
            .connect_timeout(TIMEOUT)
            .tcp_nodelay(true);
        let channel = endpoint.connect().await.map_err(|err| err.to_string())?;
        let token = format!("Bearer {token}");
        let mut token: MetadataValue<Ascii> = token.parse().map_err(|_| "bad token")?;
        token.set_sensitive(true);
        Ok(Self { channel, token })
    }

    fn request<T>(&self, message: T) -> Request<T> {
        let mut request = Request::new(message);
        let metadata = request.metadata_mut();
        metadata.insert("authorization", self.token.clone());
        request
    }

    async fn ready(&self) -> Result<Grpc<Channel>, Status> {
        let mut client = Grpc::new(self.channel.clone()).max_decoding_message_size(MOST_BYTES);
        let ready = client.ready().await;
        ready.map_err(|err| Status::unavailable(err.to_string()))?;
        Ok(client)
    }

    async fn ask<A, B>(&self, method: &'static str, message: A) -> Result<B, Status>
    where
        A: Message + 'static,
        B: Message + Default + 'static,
    {
        let mut client = self.ready().await?;
        let mut request = self.request(message);
        request.set_timeout(TIMEOUT);
        let codec = ProstCodec::<A, B>::default();
        let answer = client.unary(request, path(method), codec).await?;
        Ok(answer.into_inner())
    }

    pub async fn status(&self) -> Result<EmulatorStatus, Status> {
        self.ask("getStatus", Empty {}).await
    }

    /// Of the screen, in pixels. 0 while it is off.
    pub async fn size(&self) -> Result<(u32, u32), Status> {
        let full = ImageFormat {
            format: 2,
            ..ImageFormat::default()
        };
        let image: Image = self.ask("getScreenshot", full).await?;
        let format = image.format.unwrap_or_default();
        Ok((format.width, format.height))
    }

    /// Sends a picture whenever the screen changes.
    pub async fn pictures(&self, format: ImageFormat) -> Result<Streaming<Image>, Status> {
        let mut client = self.ready().await?;
        let codec = ProstCodec::<ImageFormat, Image>::default();
        let request = self.request(format);
        let answer = client.server_streaming(request, path("streamScreenshot"), codec);
        Ok(answer.await?.into_inner())
    }

    pub async fn touch(&self, touch: Touch) -> Result<(), Status> {
        let touches = vec![touch];
        self.ask::<_, Empty>("sendTouch", TouchEvent { touches })
            .await
            .map(drop)
    }

    pub async fn key(&self, key: &str) -> Result<(), Status> {
        let event = KeyboardEvent {
            event_type: KEYPRESS,
            key: key.to_string(),
        };
        self.ask::<_, Empty>("sendKey", event).await.map(drop)
    }

    /// The device's keyboard knows no Korean, so all text goes by the clipboard. One text at a time.
    pub async fn type_text(&self, text: &str) -> Result<(), Status> {
        let text = text.to_string();
        self.ask::<_, Empty>("setClipboard", ClipData { text })
            .await?;
        self.key("Paste").await?;
        tokio::time::sleep(PASTING).await;
        Ok(())
    }
}

fn path(method: &'static str) -> PathAndQuery {
    let path = format!("/android.emulation.control.EmulatorController/{method}");
    path.parse().expect("a method's name is a path")
}
