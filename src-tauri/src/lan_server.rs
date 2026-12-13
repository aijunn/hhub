use crate::media_library::{MediaLibrary, TagItem};
use axum::{
    body::Body,
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Serialize;
use std::{
    io::SeekFrom,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt},
};
use tokio_util::io::ReaderStream;

const MIN_LAN_PORT: u16 = 1024;

const INDEX_HTML: &str = include_str!("../lan/index.html");
const LAN_CSS: &str = include_str!("../lan/lan.css");
const LAN_JS: &str = include_str!("../lan/lan.js");

const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; base-uri 'none'; connect-src 'self'; frame-ancestors 'none'; media-src 'self'; img-src 'self' data:; script-src 'self'; style-src 'self'";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanStatus {
    pub running: bool,
    pub port: u16,
    pub lan_ip: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LanVideo {
    id: String,
    title: String,
    mime_type: String,
    file_size: u64,
    is_favorite: bool,
    tag_ids: Vec<String>,
    play_count: u64,
    created_at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LanLibrary {
    videos: Vec<LanVideo>,
    tags: Vec<TagItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlayResponse {
    play_count: u64,
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    ok: bool,
    name: &'static str,
    version: &'static str,
}

#[derive(Debug, Clone)]
struct LanState {
    library: MediaLibrary,
}

pub struct LanServer {
    library: MediaLibrary,
    running: Mutex<Option<RunningServer>>,
}

struct RunningServer {
    port: u16,
    alive: Arc<AtomicBool>,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    task: tauri::async_runtime::JoinHandle<()>,
}

impl LanServer {
    pub fn new(library: MediaLibrary) -> Self {
        Self {
            library,
            running: Mutex::new(None),
        }
    }

    pub async fn start(&self, port: u16) -> Result<LanStatus, String> {
        validate_lan_port(port)?;

        {
            let guard = self.lock()?;
            if let Some(running) = guard.as_ref() {
                if running.alive.load(Ordering::SeqCst) {
                    if running.port == port {
                        drop(guard);
                        return self.status();
                    }
                    return Err(format!(
                        "局域网播放已在端口 {} 运行，请先关闭",
                        running.port
                    ));
                }
            }
        }

        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)))
            .await
            .map_err(|err| format!("端口 {port} 无法监听：{err}"))?;
        let app = build_router(self.library.clone());
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let alive = Arc::new(AtomicBool::new(true));
        let task_alive = Arc::clone(&alive);
        let task = tauri::async_runtime::spawn(async move {
            let server = axum::serve(listener, app).with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            });
            let _ = server.await;
            task_alive.store(false, Ordering::SeqCst);
        });

        let mut guard = self.lock()?;
        if let Some(previous) = guard.replace(RunningServer {
            port,
            alive,
            shutdown: Some(shutdown_tx),
            task,
        }) {
            previous.task.abort();
        }
        drop(guard);

        self.status()
    }

    pub fn stop(&self) -> Result<(), String> {
        let mut guard = self.lock()?;
        if let Some(running) = guard.take() {
            if let Some(shutdown) = running.shutdown {
                let _ = shutdown.send(());
            }
            running.task.abort();
        }
        Ok(())
    }

    pub fn status(&self) -> Result<LanStatus, String> {
        let lan_ip = detect_lan_ip().to_string();
        let mut guard = self.lock()?;
        let finished = guard
            .as_ref()
            .map(|running| !running.alive.load(Ordering::SeqCst))
            .unwrap_or(false);
        if finished {
            guard.take();
        }

        let running_port = guard.as_ref().map(|running| running.port);
        let (running, port) = match running_port {
            Some(port) => (true, port),
            None => (false, self.library.get_lan_port()?),
        };

        Ok(LanStatus {
            running,
            port,
            lan_ip: lan_ip.clone(),
            url: if running {
                format!("http://{lan_ip}:{port}")
            } else {
                String::new()
            },
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Option<RunningServer>>, String> {
        self.running
            .lock()
            .map_err(|_| "局域网服务状态已损坏，请重启应用".to_string())
    }
}

impl Drop for LanServer {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.running.lock() {
            if let Some(running) = guard.take() {
                if let Some(shutdown) = running.shutdown {
                    let _ = shutdown.send(());
                }
                running.task.abort();
            }
        }
    }
}

pub fn validate_lan_port(port: u16) -> Result<(), String> {
    if port < MIN_LAN_PORT {
        return Err(format!(
            "端口需在 {MIN_LAN_PORT}-65535 之间，{port} 可能被系统保留或需要管理员权限"
        ));
    }

    Ok(())
}

fn detect_lan_ip() -> IpAddr {
    let detected = (|| {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect("8.8.8.8:80").ok()?;
        let ip = socket.local_addr().ok()?.ip();
        if ip.is_loopback() || ip.is_unspecified() {
            None
        } else {
            Some(ip)
        }
    })();

    detected.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

pub fn build_router(library: MediaLibrary) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/lan.css", get(styles))
        .route("/lan.js", get(script))
        .route("/api/health", get(health))
        .route("/api/library", get(list_library))
        .route("/api/videos/{id}/stream", get(stream_video))
        .route("/api/videos/{id}/play", post(record_play))
        .fallback(not_found)
        .with_state(LanState { library })
}

async fn index() -> Response {
    asset_response("text/html; charset=utf-8", INDEX_HTML)
}

async fn styles() -> Response {
    asset_response("text/css; charset=utf-8", LAN_CSS)
}

async fn script() -> Response {
    asset_response("text/javascript; charset=utf-8", LAN_JS)
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        ok: true,
        name: "hhub",
        version: env!("CARGO_PKG_VERSION"),
    })
}

async fn list_library(State(state): State<LanState>) -> Response {
    let videos = match state.library.list_videos(None) {
        Ok(videos) => videos,
        Err(err) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &err),
    };
    let tags = match state.library.list_tags() {
        Ok(tags) => tags,
        Err(err) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &err),
    };

    let videos = videos
        .into_iter()
        .map(|video| LanVideo {
            id: video.id,
            title: video.title,
            mime_type: video.mime_type,
            file_size: video.file_size,
            is_favorite: video.is_favorite,
            tag_ids: video.tag_ids,
            play_count: video.play_count,
            created_at: video.created_at,
        })
        .collect();

    Json(LanLibrary { videos, tags }).into_response()
}

async fn record_play(State(state): State<LanState>, Path(id): Path<String>) -> Response {
    match state.library.record_video_play(&id) {
        Ok(video) => Json(PlayResponse {
            play_count: video.play_count,
        })
        .into_response(),
        Err(_) => json_error(StatusCode::NOT_FOUND, "视频不存在或已被删除"),
    }
}

async fn stream_video(
    State(state): State<LanState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let info = match state.library.get_playback_info(&id) {
        Ok(info) => info,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "视频不存在或已被删除"),
    };

    let path = PathBuf::from(&info.file_path);
    let metadata = match tokio::fs::metadata(&path).await {
        Ok(metadata) if metadata.is_file() => metadata,
        _ => return json_error(StatusCode::NOT_FOUND, "视频文件已丢失"),
    };
    let file_size = metadata.len();

    let range = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(|value| parse_range_header(value, file_size))
        .unwrap_or(RangeOutcome::Full);

    let (status, start, end) = match range {
        RangeOutcome::Full => (StatusCode::OK, 0, file_size.saturating_sub(1)),
        RangeOutcome::Partial { start, end } => (StatusCode::PARTIAL_CONTENT, start, end),
        RangeOutcome::Unsatisfiable => {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{file_size}"))
                .header(header::ACCEPT_RANGES, "bytes")
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response());
        }
    };

    let mut file = match File::open(&path).await {
        Ok(file) => file,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "视频文件已丢失"),
    };
    if start > 0 && file.seek(SeekFrom::Start(start)).await.is_err() {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "读取视频文件失败");
    }

    let content_length = if file_size == 0 { 0 } else { end - start + 1 };
    let body = Body::from_stream(ReaderStream::new(file.take(content_length)));

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, info.mime_type)
        .header(header::CONTENT_LENGTH, content_length)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, max-age=0")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_DISPOSITION,
            content_disposition(&info.file_name),
        );
    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{file_size}"),
        );
    }

    builder
        .body(body)
        .unwrap_or_else(|_| json_error(StatusCode::INTERNAL_SERVER_ERROR, "构建响应失败"))
}

async fn not_found() -> Response {
    json_error(StatusCode::NOT_FOUND, "未找到该地址")
}

fn asset_response(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

fn json_error(status: StatusCode, message: &str) -> Response {
    (status, Json(serde_json::json!({ "error": message }))).into_response()
}

fn content_disposition(file_name: &str) -> String {
    let fallback: String = file_name
        .chars()
        .map(|character| {
            if character.is_ascii_graphic() && character != '"' && character != '\\' {
                character
            } else {
                '_'
            }
        })
        .collect();
    let mut encoded = String::new();
    for byte in file_name.as_bytes() {
        let character = *byte as char;
        if character.is_ascii_alphanumeric() || "!#$&+-.^_`|~".contains(character) {
            encoded.push(character);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }

    format!("inline; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeOutcome {
    Full,
    Partial { start: u64, end: u64 },
    Unsatisfiable,
}

pub fn parse_range_header(value: &str, file_size: u64) -> RangeOutcome {
    let Some(spec) = value.trim().strip_prefix("bytes=") else {
        return RangeOutcome::Full;
    };
    let spec = spec.trim();
    if spec.contains(',') {
        return RangeOutcome::Full;
    }

    let Some((start_raw, end_raw)) = spec.split_once('-') else {
        return RangeOutcome::Full;
    };
    let start_raw = start_raw.trim();
    let end_raw = end_raw.trim();

    if start_raw.is_empty() {
        let Ok(suffix_length) = end_raw.parse::<u64>() else {
            return RangeOutcome::Full;
        };
        if suffix_length == 0 || file_size == 0 {
            return RangeOutcome::Unsatisfiable;
        }
        let length = suffix_length.min(file_size);
        return RangeOutcome::Partial {
            start: file_size - length,
            end: file_size - 1,
        };
    }

    let Ok(start) = start_raw.parse::<u64>() else {
        return RangeOutcome::Full;
    };
    if start >= file_size {
        return RangeOutcome::Unsatisfiable;
    }

    let end = if end_raw.is_empty() {
        file_size - 1
    } else {
        match end_raw.parse::<u64>() {
            Ok(end) => end.min(file_size - 1),
            Err(_) => return RangeOutcome::Full,
        }
    };
    if end < start {
        return RangeOutcome::Unsatisfiable;
    }

    RangeOutcome::Partial { start, end }
}

#[cfg(test)]
mod tests {
    use super::{
        build_router, content_disposition, parse_range_header, validate_lan_port, RangeOutcome,
    };
    use crate::media_library::MediaLibrary;
    use axum::{
        body::Body,
        http::{header, Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use std::fs;
    use tempfile::TempDir;
    use tower::ServiceExt;

    fn test_library() -> (TempDir, MediaLibrary, String) {
        let temp = TempDir::new().expect("temp dir");
        let library = MediaLibrary::new(temp.path().join("library"));
        library.init().expect("init library");

        let source = temp.path().join("clip.mp4");
        fs::write(&source, b"0123456789").expect("write fixture");
        let video = library.import_video(&source).expect("import fixture");

        (temp, library, video.id)
    }

    async fn body_json(response: axum::response::Response) -> serde_json::Value {
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes();
        serde_json::from_slice(&bytes).expect("parse json")
    }

    #[test]
    fn range_full_request_when_header_is_missing_or_unsupported() {
        assert_eq!(parse_range_header("", 10), RangeOutcome::Full);
        assert_eq!(parse_range_header("items=0-1", 10), RangeOutcome::Full);
        assert_eq!(parse_range_header("bytes=abc-def", 10), RangeOutcome::Full);
        assert_eq!(parse_range_header("bytes=0-1,4-5", 10), RangeOutcome::Full);
    }

    #[test]
    fn range_parses_open_ended_and_suffix_requests() {
        assert_eq!(
            parse_range_header("bytes=0-", 10),
            RangeOutcome::Partial { start: 0, end: 9 }
        );
        assert_eq!(
            parse_range_header("bytes=-500", 10),
            RangeOutcome::Partial { start: 0, end: 9 }
        );
        assert_eq!(
            parse_range_header("bytes=-4", 10),
            RangeOutcome::Partial { start: 6, end: 9 }
        );
    }

    #[test]
    fn range_clamps_end_and_rejects_out_of_bounds() {
        assert_eq!(
            parse_range_header("bytes=2-5", 10),
            RangeOutcome::Partial { start: 2, end: 5 }
        );
        assert_eq!(
            parse_range_header("bytes=2-100", 10),
            RangeOutcome::Partial { start: 2, end: 9 }
        );
        assert_eq!(
            parse_range_header("bytes=10-", 10),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            parse_range_header("bytes=5-2", 10),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            parse_range_header("bytes=-0", 10),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            parse_range_header("bytes=0-", 0),
            RangeOutcome::Unsatisfiable
        );
    }

    #[test]
    fn lan_port_requires_unprivileged_range() {
        assert!(validate_lan_port(7788).is_ok());
        assert!(validate_lan_port(80).is_err());
    }

    #[test]
    fn content_disposition_is_ascii_safe_and_encodes_unicode() {
        let value = content_disposition("海边 日落\".mp4");

        assert!(value.is_ascii());
        assert!(value.contains("filename=\"______.mp4\""));
        assert!(value.contains("filename*=UTF-8''%E6%B5%B7%E8%BE%B9%20%E6%97%A5%E8%90%BD%22.mp4"));
    }

    #[tokio::test]
    async fn library_endpoint_returns_metadata_without_disk_paths() {
        let (_temp, library, video_id) = test_library();
        let response = build_router(library)
            .oneshot(
                Request::builder()
                    .uri("/api/library")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");

        assert_eq!(response.status(), StatusCode::OK);
        let json = body_json(response).await;
        let videos = json["videos"].as_array().expect("videos array");
        assert_eq!(videos.len(), 1);
        assert_eq!(videos[0]["id"], video_id.as_str());
        assert_eq!(videos[0]["title"], "clip");
        assert_eq!(videos[0]["mimeType"], "video/mp4");
        assert!(videos[0].get("storedPath").is_none());
        assert!(videos[0].get("fileName").is_none());
    }

    #[tokio::test]
    async fn stream_endpoint_serves_requested_range() {
        let (_temp, library, video_id) = test_library();
        let response = build_router(library)
            .oneshot(
                Request::builder()
                    .uri(format!("/api/videos/{video_id}/stream"))
                    .header(header::RANGE, "bytes=2-5")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");

        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes 2-5/10"
        );

        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes();
        assert_eq!(&bytes[..], b"2345");
    }

    #[tokio::test]
    async fn stream_endpoint_rejects_unsatisfiable_range() {
        let (_temp, library, video_id) = test_library();
        let response = build_router(library)
            .oneshot(
                Request::builder()
                    .uri(format!("/api/videos/{video_id}/stream"))
                    .header(header::RANGE, "bytes=50-")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");

        assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(
            response.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes */10"
        );
    }

    #[tokio::test]
    async fn stream_endpoint_supports_unicode_file_names() {
        let temp = TempDir::new().expect("temp dir");
        let library = MediaLibrary::new(temp.path().join("library"));
        library.init().expect("init library");
        let source = temp.path().join("海边日落.mp4");
        fs::write(&source, b"0123456789").expect("write fixture");
        let video = library.import_video(&source).expect("import fixture");

        let response = build_router(library)
            .oneshot(
                Request::builder()
                    .uri(format!("/api/videos/{}/stream", video.id))
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");

        assert_eq!(response.status(), StatusCode::OK);
        let disposition = response
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .expect("content disposition")
            .to_str()
            .expect("ascii header");
        assert!(disposition.contains("filename*=UTF-8''"));
    }

    #[tokio::test]
    async fn play_endpoint_increments_play_count() {
        let (_temp, library, video_id) = test_library();
        let router = build_router(library.clone());

        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/videos/{video_id}/play"))
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["playCount"], 1);

        let videos = library.list_videos(None).expect("list videos");
        assert_eq!(videos[0].play_count, 1);
    }

    #[tokio::test]
    async fn unknown_video_returns_not_found() {
        let (_temp, library, _video_id) = test_library();
        let response = build_router(library)
            .oneshot(
                Request::builder()
                    .uri("/api/videos/not-a-real-id/stream")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn controller_starts_a_real_socket_and_stops() {
        use std::io::{BufRead, BufReader, Write};
        use std::time::Duration;

        let temp = TempDir::new().expect("temp dir");
        let library = MediaLibrary::new(temp.path().join("library"));
        library.init().expect("init library");
        let server = super::LanServer::new(library);

        let port = {
            let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("probe port");
            probe.local_addr().expect("probe addr").port()
        };

        let status = tauri::async_runtime::block_on(server.start(port)).expect("start server");
        assert!(status.running);
        assert_eq!(status.port, port);

        let mut stream =
            std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect to server");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        write!(
            stream,
            "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
        )
        .expect("write request");

        let mut reader = BufReader::new(stream);
        let mut status_line = String::new();
        reader.read_line(&mut status_line).expect("read status");
        assert!(
            status_line.contains("200"),
            "unexpected status: {status_line}"
        );

        server.stop().expect("stop server");
        assert!(!server.status().expect("status").running);
    }
}
