//! Skema protobuf TikTok LIVE (hanya field yang dipakai; field lain diabaikan prost).
//! Nomor field diambil dari skema `tiktok-live-proto` yang dipakai library lama.

use prost::Message;
use std::collections::HashMap;

#[derive(Clone, PartialEq, Message)]
pub struct PushHeader {
    #[prost(string, tag = "1")]
    pub key: String,
    #[prost(string, tag = "2")]
    pub value: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct PushFrame {
    #[prost(int64, tag = "1")]
    pub seq_id: i64,
    #[prost(int64, tag = "2")]
    pub log_id: i64,
    #[prost(int64, tag = "3")]
    pub service: i64,
    #[prost(int64, tag = "4")]
    pub method: i64,
    #[prost(message, repeated, tag = "5")]
    pub headers: Vec<PushHeader>,
    #[prost(string, tag = "6")]
    pub payload_encoding: String,
    #[prost(string, tag = "7")]
    pub payload_type: String,
    #[prost(bytes = "vec", tag = "8")]
    pub payload: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoMessage {
    #[prost(string, tag = "1")]
    pub method: String,
    #[prost(bytes = "vec", tag = "2")]
    pub payload: Vec<u8>,
    #[prost(int64, tag = "3")]
    pub msg_id: i64,
    #[prost(int32, tag = "4")]
    pub msg_type: i32,
    #[prost(int64, tag = "5")]
    pub offset: i64,
    #[prost(bool, tag = "6")]
    pub is_history: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct FetchResult {
    #[prost(message, repeated, tag = "1")]
    pub messages: Vec<ProtoMessage>,
    #[prost(string, tag = "2")]
    pub cursor: String,
    #[prost(int64, tag = "3")]
    pub fetch_interval: i64,
    #[prost(int64, tag = "4")]
    pub now: i64,
    #[prost(string, tag = "5")]
    pub internal_ext: String,
    #[prost(int32, tag = "6")]
    pub fetch_type: i32,
    #[prost(map = "string, string", tag = "7")]
    pub route_params: HashMap<String, String>,
    #[prost(int64, tag = "8")]
    pub heartbeat_duration: i64,
    #[prost(bool, tag = "9")]
    pub need_ack: bool,
    #[prost(string, tag = "10")]
    pub push_server: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct HeartBeat {
    #[prost(int64, tag = "1")]
    pub room_id: i64,
    #[prost(int64, tag = "2")]
    pub send_packet_seq_id: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct ImEnterRoom {
    #[prost(int64, tag = "1")]
    pub room_id: i64,
    #[prost(string, tag = "2")]
    pub room_tag: String,
    #[prost(string, tag = "3")]
    pub live_region: String,
    #[prost(int64, tag = "4")]
    pub live_id: i64,
    #[prost(string, tag = "5")]
    pub identity: String,
    #[prost(string, tag = "6")]
    pub cursor: String,
    #[prost(int64, tag = "7")]
    pub account_type: i64,
    #[prost(int64, tag = "8")]
    pub enter_unique_id: i64,
    #[prost(string, tag = "9")]
    pub filter_welcome_msg: String,
    #[prost(bool, tag = "10")]
    pub is_anchor_continue_keep_msg: bool,
}

// ------------------------------------------------------------ pesan konten

#[derive(Clone, PartialEq, Message)]
pub struct ImageModel {
    #[prost(string, repeated, tag = "1")]
    pub url_list: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Text {
    #[prost(string, tag = "1")]
    pub key: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct Common {
    #[prost(string, tag = "1")]
    pub method: String,
    #[prost(int64, tag = "2")]
    pub msg_id: i64,
    #[prost(message, optional, tag = "8")]
    pub display_text: Option<Text>,
}

#[derive(Clone, PartialEq, Message)]
pub struct User {
    #[prost(int64, tag = "1")]
    pub id: i64,
    #[prost(string, tag = "3")]
    pub nickname: String,
    #[prost(message, optional, tag = "9")]
    pub avatar_thumb: Option<ImageModel>,
    #[prost(message, optional, tag = "10")]
    pub avatar_medium: Option<ImageModel>,
    #[prost(message, optional, tag = "11")]
    pub avatar_large: Option<ImageModel>,
    #[prost(string, tag = "38")]
    pub display_id: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct EmoteModel {
    #[prost(string, tag = "1")]
    pub emote_id: String,
    #[prost(message, optional, tag = "2")]
    pub image: Option<ImageModel>,
}

#[derive(Clone, PartialEq, Message)]
pub struct EmoteWithIndex {
    #[prost(int32, tag = "1")]
    pub index: i32,
    #[prost(message, optional, tag = "2")]
    pub emote: Option<EmoteModel>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ChatMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<Common>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<User>,
    #[prost(string, tag = "3")]
    pub content: String,
    #[prost(message, repeated, tag = "13")]
    pub emotes: Vec<EmoteWithIndex>,
}

#[derive(Clone, PartialEq, Message)]
pub struct EmoteChatMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<Common>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<User>,
    #[prost(message, repeated, tag = "3")]
    pub emote_list: Vec<EmoteModel>,
}

#[derive(Clone, PartialEq, Message)]
pub struct MemberMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<Common>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<User>,
}

#[derive(Clone, PartialEq, Message)]
pub struct LikeMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<Common>,
    #[prost(int32, tag = "2")]
    pub count: i32,
    #[prost(int64, tag = "3")]
    pub total: i64,
    #[prost(message, optional, tag = "5")]
    pub user: Option<User>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Gift {
    #[prost(message, optional, tag = "1")]
    pub image: Option<ImageModel>,
    #[prost(int64, tag = "5")]
    pub id: i64,
    #[prost(int32, tag = "11")]
    pub gift_type: i32,
    #[prost(int32, tag = "12")]
    pub diamond_count: i32,
    #[prost(string, tag = "16")]
    pub name: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct GiftMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<Common>,
    #[prost(int64, tag = "2")]
    pub gift_id: i64,
    #[prost(int32, tag = "5")]
    pub repeat_count: i32,
    #[prost(int32, tag = "6")]
    pub combo_count: i32,
    #[prost(message, optional, tag = "7")]
    pub user: Option<User>,
    #[prost(int32, tag = "9")]
    pub repeat_end: i32,
    #[prost(message, optional, tag = "15")]
    pub gift: Option<Gift>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Contributor {
    #[prost(int64, tag = "1")]
    pub score: i64,
    #[prost(message, optional, tag = "2")]
    pub user: Option<User>,
    #[prost(int64, tag = "3")]
    pub rank: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct RoomUserSeqMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<Common>,
    #[prost(message, repeated, tag = "2")]
    pub ranks: Vec<Contributor>,
    /// Jumlah penonton aktif saat ini.
    #[prost(int64, tag = "3")]
    pub total: i64,
    #[prost(int64, tag = "7")]
    pub total_user: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct SocialMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<Common>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<User>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ControlMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<Common>,
    #[prost(int32, tag = "2")]
    pub action: i32,
}

pub const CONTROL_STREAM_ENDED: i32 = 3;
pub const CONTROL_STREAM_SUSPENDED: i32 = 4;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_roundtrip_keeps_field_numbers() {
        let msg = ChatMessage {
            common: None,
            user: Some(User {
                id: 7,
                nickname: "Budi".into(),
                avatar_thumb: Some(ImageModel {
                    url_list: vec!["https://x/a.webp".into()],
                }),
                avatar_medium: None,
                avatar_large: None,
                display_id: "budi_01".into(),
            }),
            content: "halo semua".into(),
            emotes: vec![EmoteWithIndex {
                index: 3,
                emote: Some(EmoteModel {
                    emote_id: "e1".into(),
                    image: Some(ImageModel {
                        url_list: vec!["https://x/e.png".into()],
                    }),
                }),
            }],
        };
        let bytes = msg.encode_to_vec();
        // field 3 (content), wire type 2 => tag 0x1A
        assert!(bytes.windows(2).any(|w| w == [0x1A, 10]));
        let back = ChatMessage::decode(bytes.as_slice()).unwrap();
        assert_eq!(back.content, "halo semua");
        assert_eq!(back.user.unwrap().display_id, "budi_01");
        assert_eq!(back.emotes.len(), 1);
    }

    #[test]
    fn fetch_result_with_route_params() {
        let mut fr = FetchResult::default();
        fr.cursor = "c1".into();
        fr.internal_ext = "ext".into();
        fr.need_ack = true;
        fr.push_server = "wss://example.tiktok.com/ws".into();
        fr.route_params.insert("k".into(), "v".into());
        fr.messages.push(ProtoMessage {
            method: "WebcastChatMessage".into(),
            ..Default::default()
        });
        let back = FetchResult::decode(fr.encode_to_vec().as_slice()).unwrap();
        assert_eq!(back.push_server, "wss://example.tiktok.com/ws");
        assert_eq!(back.route_params.get("k").map(String::as_str), Some("v"));
        assert!(back.need_ack);
        assert_eq!(back.messages[0].method, "WebcastChatMessage");
    }

    #[test]
    fn push_frame_ack_shape() {
        let f = PushFrame {
            log_id: 99,
            payload_encoding: "pb".into(),
            payload_type: "ack".into(),
            payload: b"ext".to_vec(),
            ..Default::default()
        };
        let back = PushFrame::decode(f.encode_to_vec().as_slice()).unwrap();
        assert_eq!(back.log_id, 99);
        assert_eq!(back.payload_type, "ack");
        assert_eq!(back.payload, b"ext");
    }
}
