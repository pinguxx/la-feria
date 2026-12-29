use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        DefaultBodyLimit, Path, State,
    },
    http::{
        header::{
            CACHE_CONTROL, CONTENT_TYPE, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
        },
        HeaderValue, Method, StatusCode,
    },
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
use tokio::sync::broadcast;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

pub mod db;
use db::Database;

const VALID_GAME_IDS: &[&str] = &[
    "canicas",
    "rayuela",
    "basta",
    "conquian",
    "loteria",
    "pirinola",
    "shoots_ladders",
    "oca",
];

const MINI_FERIA_DAILY_LIMIT: i64 = 5;

#[derive(Clone)]
pub struct AppState {
    pub visitors_count: Arc<AtomicUsize>,
    pub tickets_redeemed: Arc<AtomicUsize>,
    pub tx: broadcast::Sender<String>,
    pub start_time: Instant,
    pub db: Database,
    pub reward_rate_limits: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
    pub pin_login_attempts: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

fn check_rate_limit(
    map: &Arc<Mutex<HashMap<String, Vec<Instant>>>>,
    key: &str,
    max_events: usize,
    window_secs: u64,
    record: bool,
) -> bool {
    let mut guard = map.lock().unwrap();
    let now = Instant::now();
    let entry = guard.entry(key.to_string()).or_default();
    entry.retain(|t| now.duration_since(*t).as_secs() < window_secs);
    if entry.len() >= max_events {
        return false;
    }
    if record {
        entry.push(now);
    }
    true
}

fn is_allowed_origin(origin: &HeaderValue) -> bool {
    let Ok(s) = origin.to_str() else {
        return false;
    };
    const EXACT: &[&str] = &[
        "https://pinguxx.github.io",
        "https://canicas.onrender.com",
        "https://rayuela-tgrr.onrender.com",
        "https://basta-azbj.onrender.com",
        "https://conquian-31gh.onrender.com",
        "https://loteria-zhet.onrender.com",
        "https://pirinola.onrender.com",
        "https://shoots-ladders.onrender.com",
        "https://oca-ox87.onrender.com",
    ];
    if EXACT.contains(&s) {
        return true;
    }
    if s.starts_with("https://la-feria") && s.ends_with(".onrender.com") {
        return true;
    }
    if s.starts_with("http://localhost:")
        || s == "http://localhost"
        || s.starts_with("http://127.0.0.1:")
        || s == "http://127.0.0.1"
    {
        return true;
    }
    false
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GameInfo {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub category: String,
    pub tech: Vec<String>,
    pub repo_url: String,
    pub play_url: String,
    pub description: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PrizeInfo {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub cost: usize,
    pub phrase: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StatsResponse {
    pub active_visitors: usize,
    pub total_tickets_redeemed: usize,
    pub uptime_seconds: u64,
    pub version: &'static str,
    pub server_engine: &'static str,
}

#[derive(Debug, Deserialize)]
pub struct RedeemRequest {
    pub prize_id: String,
    pub user_tickets: usize,
}

#[derive(Debug, Serialize)]
pub struct RedeemResponse {
    pub success: bool,
    pub message: String,
    pub prize_name: Option<String>,
    pub remaining_tickets: usize,
}

fn get_catalog_games() -> Vec<GameInfo> {
    vec![
        GameInfo {
            id: "canicas".into(),
            title: "Canicas Mexicanas 3D".into(),
            subtitle: "Feria de Clavos & Patio de Tierra".into(),
            icon: "🔮".into(),
            category: "Destreza & Puntería".into(),
            tech: vec!["Multijugador".into(), "Física 3D".into()],
            repo_url: "https://github.com/pinguxx/canicas".into(),
            play_url: "https://canicas.onrender.com".into(),
            description: "Tablero tradicional de feria con 56 clavos de latón, hoyitos de puntaje y modos de patio (El Círculo y La Hoyita).".into(),
        },
        GameInfo {
            id: "rayuela".into(),
            title: "Rayuela Mexicana".into(),
            subtitle: "El Cajón de Barro & Tirada a la Raya".into(),
            icon: "🪙".into(),
            category: "Destreza & Puntería".into(),
            tech: vec!["Multijugador".into(), "Física 2.5D".into(), "Foto-Finish".into()],
            repo_url: "https://github.com/pinguxx/rayuela".into(),
            play_url: "https://rayuela-tgrr.onrender.com".into(),
            description: "Juego tradicional de precisión con monedas arrojadas en arco parabólico hacia el cajón de arcilla húmeda con cámara foto-finish.".into(),
        },
        GameInfo {
            id: "basta".into(),
            title: "Basta Online".into(),
            subtitle: "Stop / Tutti Frutti Tradicional".into(),
            icon: "✏️".into(),
            category: "Palabras & Mente".into(),
            tech: vec!["Multijugador".into(), "Bots".into()],
            repo_url: "https://github.com/pinguxx/basta".into(),
            play_url: "https://basta-azbj.onrender.com".into(),
            description: "Clásico juego de agilidad mental con cuaderno escolar, bots divertidos y votación de palabras.".into(),
        },
        GameInfo {
            id: "conquian".into(),
            title: "Conquián Mexicano".into(),
            subtitle: "Rummy Tradicional de 2 a 6 Jugadores".into(),
            icon: "🃏".into(),
            category: "Tablero & Cartas".into(),
            tech: vec!["2–6 Jugadores".into(), "Baraja Española".into(), "¡Obligado!".into()],
            repo_url: "https://github.com/pinguxx/conquian".into(),
            play_url: "https://conquian-31gh.onrender.com".into(),
            description: "El antepasado del Rummy jugado con Baraja Española de 40 cartas, tercias, corridas, ¡Obligado! y pozo acumulado en Tablas.".into(),
        },
        GameInfo {
            id: "loteria".into(),
            title: "Lotería Mexicana".into(),
            subtitle: "Tablas, Frijolitos y Gritón".into(),
            icon: "🎴".into(),
            category: "¡Lotería Tradicional!".into(),
            tech: vec!["54 Cartas".into(), "Cantador".into()],
            repo_url: "https://github.com/pinguxx/loteria".into(),
            play_url: "https://loteria-zhet.onrender.com".into(),
            description: "¡Corre y se va! Las 54 cartas oficiales, frijolitos para marcar, cantador automático y multijugador sincronizado.".into(),
        },
        GameInfo {
            id: "pirinola".into(),
            title: "La Pirinola".into(),
            subtitle: "Toma Todo & Pozo de Fichas".into(),
            icon: "🌀".into(),
            category: "Toma Todo & Azar".into(),
            tech: vec!["Física 3D".into(), "Apuestas".into()],
            repo_url: "https://github.com/pinguxx/pirinola".into(),
            play_url: "https://pirinola.onrender.com".into(),
            description: "Giro físico en 3D de pirinola de 6 caras con pozo central de monedas y apuestas comunitarias en vivo.".into(),
        },
        GameInfo {
            id: "shoots_ladders".into(),
            title: "Serpientes y Escaleras".into(),
            subtitle: "El Tablero de 100 Casillas".into(),
            icon: "🐍".into(),
            category: "Tablero Familiar".into(),
            tech: vec!["100 Casillas".into(), "Dados 3D".into()],
            repo_url: "https://github.com/pinguxx/shoots_ladders".into(),
            play_url: "https://shoots-ladders.onrender.com".into(),
            description: "Ascensos por escaleras de madera y resbalones en víboras sobre el legendario tablero ilustrado de 100 casillas.".into(),
        },
        GameInfo {
            id: "oca".into(),
            title: "El Juego de la Oca".into(),
            subtitle: "De Oca a Oca y Tiro Porque Me Toca".into(),
            icon: "🪿".into(),
            category: "Clásico de Mesa".into(),
            tech: vec!["63 Casillas".into(), "Dados Dobles".into()],
            repo_url: "https://github.com/pinguxx/oca".into(),
            play_url: "https://oca-ox87.onrender.com".into(),
            description: "Espiral clásica de 63 casillas con el puente, la posada, el pozo, el laberinto, la cárcel y la calavera.".into(),
        },
    ]
}

fn get_prizes_list() -> Vec<PrizeInfo> {
    vec![
        PrizeInfo {
            id: "puerquito".into(),
            name: "Alcancía de Puerquito de Yeso".into(),
            icon: "🐷".into(),
            cost: 5,
            phrase: "¡A romperla cuando esté llena!".into(),
        },
        PrizeInfo {
            id: "luchador".into(),
            name: "Luchador con Rebabas de Plástico".into(),
            icon: "🤼".into(),
            cost: 10,
            phrase: "¡El Santo contra las momias!".into(),
        },
        PrizeInfo {
            id: "algodon".into(),
            name: "Algodón de Azúcar Rosa".into(),
            icon: "🍭".into(),
            cost: 15,
            phrase: "¡Dulce y esponjoso de feria!".into(),
        },
        PrizeInfo {
            id: "pajarito".into(),
            name: "Silbato de Pajarito con Agua".into(),
            icon: "🐦".into(),
            cost: 20,
            phrase: "¡Póngale agua para que trine!".into(),
        },
        PrizeInfo {
            id: "trompo".into(),
            name: "Trompo de Madera con Piola".into(),
            icon: "🪀".into(),
            cost: 25,
            phrase: "¡Sáquelo a bailar en la uña!".into(),
        },
    ]
}

pub fn app_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin: &HeaderValue, _| {
            is_allowed_origin(origin)
        }))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([CONTENT_TYPE, axum::http::header::AUTHORIZATION]);

    Router::new()
        .route("/health", get(health_handler))
        .route("/ready", get(ready_handler))
        .route("/api/games", get(games_handler))
        .route("/api/prizes", get(prizes_handler))
        .route("/api/stats", get(stats_handler))
        .route("/api/redeem", post(redeem_handler))
        .route("/api/launch-token", post(create_launch_token_handler))
        .route("/api/passport/quick", post(create_quick_passport_handler))
        .route("/api/passport/profile", post(update_profile_handler))
        .route("/api/passport/{id}", get(get_passport_handler))
        .route(
            "/api/passport/{id}/progress",
            get(get_passport_progress_handler),
        )
        .route("/api/passport/pin", post(set_pin_handler))
        .route("/api/passport/login", post(login_pin_handler))
        .route("/api/rewards/award", post(award_rewards_handler))
        .route("/api/passport/redeem", post(passport_redeem_handler))
        .route("/api/challenges/claim", post(claim_challenge_handler))
        .route("/api/mesa/create", post(create_mesa_handler))
        .route("/api/mesa/{code}", get(get_mesa_handler))
        .route("/api/mesa/{code}/join", post(join_mesa_handler))
        .route("/api/mesa/{code}/vote", post(vote_mesa_handler))
        .route("/api/mesa/{code}/launch", post(launch_mesa_handler))
        .route("/api/mesa/{code}/favorites", post(favorite_mesa_handler))
        .route("/api/leaderboard", get(global_leaderboard_handler))
        .route("/api/leaderboard/{game_id}", get(game_leaderboard_handler))
        .route("/ws", get(ws_handler))
        .fallback_service(ServeDir::new(if std::path::Path::new("public").is_dir() {
            "public"
        } else if std::path::Path::new("/app/public").is_dir() {
            "/app/public"
        } else {
            "public"
        }))
        .layer(cors)
        .layer(DefaultBodyLimit::max(128 * 1024))
        .layer(SetResponseHeaderLayer::overriding(
            X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            X_FRAME_OPTIONS,
            HeaderValue::from_static("SAMEORIGIN"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            CACHE_CONTROL,
            HeaderValue::from_static("no-cache"),
        ))
        .with_state(state)
}

async fn health_handler() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "app": "la-feria",
        "version": env!("CARGO_PKG_VERSION"),
        "language": "Rust",
        "framework": "Axum 0.8 + Tokio",
    }))
}

async fn ready_handler(State(state): State<AppState>) -> impl IntoResponse {
    match state.db.get_global_leaderboard(1) {
        Ok(_) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "ready",
                "database": "connected",
                "app": "la-feria"
            })),
        ),
        Err(e) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({
                "status": "not_ready",
                "database_error": e.to_string()
            })),
        ),
    }
}

async fn games_handler() -> impl IntoResponse {
    Json(get_catalog_games())
}

async fn prizes_handler() -> impl IntoResponse {
    Json(get_prizes_list())
}

async fn stats_handler(State(state): State<AppState>) -> impl IntoResponse {
    let stats = StatsResponse {
        active_visitors: state.visitors_count.load(Ordering::Relaxed),
        total_tickets_redeemed: state.tickets_redeemed.load(Ordering::Relaxed),
        uptime_seconds: state.start_time.elapsed().as_secs(),
        version: env!("CARGO_PKG_VERSION"),
        server_engine: "Rust (Axum + Tokio + WebSockets)",
    };
    Json(stats)
}

async fn redeem_handler(
    State(_state): State<AppState>,
    Json(_payload): Json<RedeemRequest>,
) -> impl IntoResponse {
    (
        StatusCode::GONE,
        Json(serde_json::json!({
            "success": false,
            "message": "Este endpoint fue deshabilitado por seguridad. Usa /api/passport/redeem.",
            "message_en": "This endpoint was disabled for security. Use /api/passport/redeem."
        })),
    )
}

#[derive(Debug, Deserialize)]
pub struct QuickPassportRequest {
    pub nickname: String,
    pub avatar: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateProfileRequest {
    pub id: String,
    pub nickname: String,
    pub avatar: String,
}

#[derive(Debug, Deserialize)]
pub struct SetPinRequest {
    pub id: String,
    pub pin: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginPinRequest {
    pub nickname: String,
    pub pin: String,
}

#[derive(Debug, Deserialize)]
pub struct AwardRewardRequest {
    pub launch_token: Option<String>,
    pub passport_id: Option<String>,
    pub game_id: String,
    pub mesa_code: Option<String>,
    pub coins: i64,
    pub tickets: i64,
    pub score: i64,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LaunchTokenRequest {
    pub passport_id: String,
    pub game_id: String,
    pub mesa_code: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateMesaRequest {
    pub name: String,
    pub passport_id: String,
    pub nickname: String,
    pub avatar: String,
}

#[derive(Debug, Deserialize)]
pub struct JoinMesaRequest {
    pub passport_id: String,
    pub nickname: String,
    pub avatar: String,
}

#[derive(Debug, Deserialize)]
pub struct VoteMesaRequest {
    pub passport_id: String,
    pub game_id: String,
}

#[derive(Debug, Deserialize)]
pub struct LaunchMesaRequest {
    pub passport_id: String,
    pub game_id: String,
    pub room_code: Option<String>,
    pub room_url: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FavoriteMesaRequest {
    pub game_id: String,
}

#[derive(Debug, Deserialize)]
pub struct ClaimChallengeRequest {
    pub passport_id: String,
    pub challenge_id: String,
}

#[derive(Debug, Deserialize)]
pub struct PassportRedeemRequest {
    pub passport_id: String,
    pub prize_id: String,
}

fn current_seasonal_event(ts: i64) -> serde_json::Value {
    // Compute approximate UTC month from unix timestamp
    let days = ts.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };

    match month {
        12 => serde_json::json!({
            "id": "posadas",
            "icon": "🎄",
            "title_es": "Feria Navideña y Posadas",
            "title_en": "Christmas Fair & Posadas",
            "desc_es": "Reúne a tu familia desde cualquier país para jugar Lotería y Pirinola en las posadas.",
            "desc_en": "Gather your family across borders for Loteria and Pirinola holiday nights."
        }),
        10 | 11 => serde_json::json!({
            "id": "muertos",
            "icon": "🌼",
            "title_es": "Feria de Día de Muertos",
            "title_en": "Day of the Dead Fair",
            "desc_es": "Cempasúchil, calaveritas y partidas tradicionales para honrar nuestras raíces.",
            "desc_en": "Marigolds, sugar skulls, and classic games celebrating our heritage."
        }),
        9 => serde_json::json!({
            "id": "patrias",
            "icon": "🇲🇽",
            "title_es": "Feria de Fiestas Patrias",
            "title_en": "Mexican Independence Fair",
            "desc_es": "¡Viva México! Reta a tu familia en Conquián, Basta y Rayuela esta semana.",
            "desc_en": "Challenge your family in Conquian, Basta, and Rayuela all week."
        }),
        _ => serde_json::json!({
            "id": "pueblo",
            "icon": "🎡",
            "title_es": "Gran Feria de Pueblo",
            "title_en": "Grand Town Fair",
            "desc_es": "Los 8 puestos clásicos abiertos las 24 horas para jugar en familia.",
            "desc_en": "All 8 classic booths open 24/7 for family game nights."
        }),
    }
}

fn challenge_definitions() -> Vec<(&'static str, &'static str, i64, i64, i64, &'static str)> {
    // (id, period, target, coins, tickets, game_filter)
    vec![
        ("daily_play_1", "daily", 1, 20, 2, "any"),
        ("daily_mini_2", "daily", 2, 15, 2, "mini_feria"),
        ("weekly_variety_3", "weekly", 3, 60, 6, "distinct"),
        ("weekly_loteria_3", "weekly", 3, 50, 5, "loteria"),
    ]
}

async fn create_quick_passport_handler(
    State(state): State<AppState>,
    Json(payload): Json<QuickPassportRequest>,
) -> Result<Json<db::Passport>, (StatusCode, String)> {
    state
        .db
        .create_guest_passport(&payload.nickname, &payload.avatar)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn update_profile_handler(
    State(state): State<AppState>,
    Json(payload): Json<UpdateProfileRequest>,
) -> Result<Json<db::Passport>, (StatusCode, String)> {
    state
        .db
        .upsert_profile(&payload.id, &payload.nickname, &payload.avatar)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn get_passport_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<db::Passport>, StatusCode> {
    match state.db.get_passport(&id) {
        Ok(Some(p)) => Ok(Json(p)),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn get_passport_progress_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let progress = state
        .db
        .get_passport_progress(&id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let now = db::current_timestamp();
    let event = current_seasonal_event(now);

    let challenges: Vec<serde_json::Value> = challenge_definitions()
        .into_iter()
        .map(|(cid, period, target, coins, tickets, filter)| {
            let current = match filter {
                "any" => progress.today_total,
                "distinct" => progress.games_played_ids.len() as i64,
                "mini_feria" => *progress.today_by_game.get("mini_feria").unwrap_or(&0),
                game => {
                    if period == "daily" {
                        *progress.today_by_game.get(game).unwrap_or(&0)
                    } else {
                        *progress.week_by_game.get(game).unwrap_or(&0)
                    }
                }
            };
            let claimed = progress.claimed_challenges.iter().any(|c| c == cid);
            serde_json::json!({
                "id": cid,
                "period": period,
                "target": target,
                "current": current.min(target),
                "coins": coins,
                "tickets": tickets,
                "claimed": claimed,
                "can_claim": !claimed && current >= target,
            })
        })
        .collect();

    Ok(Json(serde_json::json!({
        "redeemed_prizes": progress.redeemed_prizes,
        "achievements": progress.achievements,
        "games_played_ids": progress.games_played_ids,
        "challenges": challenges,
        "seasonal_event": event,
        "mini_feria_today_plays": *progress.today_by_game.get("mini_feria").unwrap_or(&0),
        "mini_feria_daily_limit": MINI_FERIA_DAILY_LIMIT,
    })))
}

async fn claim_challenge_handler(
    State(state): State<AppState>,
    Json(payload): Json<ClaimChallengeRequest>,
) -> Result<Json<db::Passport>, (StatusCode, String)> {
    let Some((_, period, target, reward_coins, reward_tickets, filter)) = challenge_definitions()
        .into_iter()
        .find(|(cid, _, _, _, _, _)| *cid == payload.challenge_id)
    else {
        return Err((StatusCode::NOT_FOUND, "Reto no encontrado".into()));
    };

    let progress = state
        .db
        .get_passport_progress(&payload.passport_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let current = match filter {
        "any" => progress.today_total,
        "distinct" => progress.games_played_ids.len() as i64,
        "mini_feria" => *progress.today_by_game.get("mini_feria").unwrap_or(&0),
        game => {
            if period == "daily" {
                *progress.today_by_game.get(game).unwrap_or(&0)
            } else {
                *progress.week_by_game.get(game).unwrap_or(&0)
            }
        }
    };

    if current < target {
        return Err((
            StatusCode::BAD_REQUEST,
            "Aún no cumples el objetivo de este reto".into(),
        ));
    }

    let period_key = if period == "daily" {
        progress.day_key
    } else {
        progress.week_key
    };

    match state.db.claim_challenge(
        &payload.passport_id,
        &payload.challenge_id,
        &period_key,
        reward_coins,
        reward_tickets,
    ) {
        Ok(Ok(p)) => Ok(Json(p)),
        Ok(Err(msg)) => Err((StatusCode::BAD_REQUEST, msg.into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn create_launch_token_handler(
    State(state): State<AppState>,
    Json(payload): Json<LaunchTokenRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let game_id = payload.game_id.trim();
    if game_id != "mini_feria" && !VALID_GAME_IDS.contains(&game_id) {
        return Err((StatusCode::BAD_REQUEST, "Juego no válido".into()));
    }

    match state.db.create_launch_token(
        &payload.passport_id,
        game_id,
        payload.mesa_code.as_deref(),
        4 * 3600,
    ) {
        Ok(Some((token, expires_at))) => Ok(Json(serde_json::json!({
            "token": token,
            "expires_at": expires_at,
            "game_id": game_id,
        }))),
        Ok(None) => Err((StatusCode::NOT_FOUND, "Pasaporte no encontrado".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn set_pin_handler(
    State(state): State<AppState>,
    Json(payload): Json<SetPinRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if payload.pin.len() < 4 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El PIN debe tener al menos 4 dígitos".into(),
        ));
    }
    match state.db.set_pin(&payload.id, &payload.pin) {
        Ok(true) => Ok(Json(serde_json::json!({ "success": true }))),
        Ok(false) => Err((StatusCode::NOT_FOUND, "Pasaporte no encontrado".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn login_pin_handler(
    State(state): State<AppState>,
    Json(payload): Json<LoginPinRequest>,
) -> Result<Json<db::Passport>, (StatusCode, String)> {
    let key = payload.nickname.trim().to_lowercase();
    if !check_rate_limit(&state.pin_login_attempts, &key, 5, 60, false) {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            "Demasiados intentos. Espera un minuto.".into(),
        ));
    }
    match state.db.login_with_pin(&payload.nickname, &payload.pin) {
        Ok(Some(p)) => Ok(Json(p)),
        Ok(None) => {
            check_rate_limit(&state.pin_login_attempts, &key, 5, 60, true);
            Err((StatusCode::UNAUTHORIZED, "Apodo o PIN incorrecto".into()))
        }
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn award_rewards_handler(
    State(state): State<AppState>,
    Json(payload): Json<AwardRewardRequest>,
) -> Result<Json<db::Passport>, (StatusCode, String)> {
    let clean_game = payload.game_id.trim();
    if clean_game != "mini_feria" && !VALID_GAME_IDS.contains(&clean_game) {
        return Err((StatusCode::BAD_REQUEST, "Juego no válido".into()));
    }

    let (resolved_passport_id, token_mesa_code) =
        if let Some(tok) = payload.launch_token.as_deref().filter(|t| !t.is_empty()) {
            match state.db.verify_launch_token(tok, clean_game) {
                Ok(Some((pid, mcode))) => (pid, mcode),
                Ok(None) => {
                    return Err((
                        StatusCode::UNAUTHORIZED,
                        "Token de juego inválido o expirado".into(),
                    ))
                }
                Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
            }
        } else if let Some(pid) = payload.passport_id.as_deref().filter(|p| !p.is_empty()) {
            (pid.to_string(), None)
        } else {
            return Err((
                StatusCode::BAD_REQUEST,
                "Se requiere launch_token o passport_id".into(),
            ));
        };

    if !check_rate_limit(
        &state.reward_rate_limits,
        &resolved_passport_id,
        20,
        60,
        true,
    ) {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            "Demasiadas recompensas seguidas. Espera un momento.".into(),
        ));
    }

    if clean_game == "mini_feria" {
        let played_today = state
            .db
            .count_today_game_plays(&resolved_passport_id, "mini_feria")
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if played_today >= MINI_FERIA_DAILY_LIMIT {
            return Err((
                StatusCode::TOO_MANY_REQUESTS,
                "Límite diario de 5 tiros en el Puesto de la Suerte alcanzado".into(),
            ));
        }
    }

    let (max_coins, max_tickets, max_score) = if clean_game == "mini_feria" {
        (100, 3, 100)
    } else {
        (150, 10, 10_000)
    };
    let safe_coins = payload.coins.clamp(0, max_coins);
    let safe_tickets = payload.tickets.clamp(0, max_tickets);
    let safe_score = payload.score.clamp(0, max_score);

    match state.db.award_rewards(
        &resolved_passport_id,
        clean_game,
        safe_coins,
        safe_tickets,
        safe_score,
        payload.note.as_deref(),
    ) {
        Ok(Some(p)) => {
            let mesa_code = token_mesa_code.or(payload.mesa_code);
            if let Some(code) = mesa_code.as_deref().filter(|c| !c.trim().is_empty()) {
                let pts = safe_coins.max(10);
                if state
                    .db
                    .add_mesa_points(code, &resolved_passport_id, pts, 1)
                    .unwrap_or(false)
                {
                    let msg = serde_json::json!({
                        "type": "mesa_update",
                        "code": code.trim().to_uppercase(),
                    });
                    let _ = state.tx.send(msg.to_string());
                }
            }

            let _ = state
                .db
                .evaluate_and_unlock_achievements(&resolved_passport_id);

            let announcement = serde_json::json!({
                "type": "reward_earned",
                "nickname": p.nickname,
                "coins": safe_coins,
                "tickets": safe_tickets,
                "game_id": clean_game,
            });
            let _ = state.tx.send(announcement.to_string());
            Ok(Json(p))
        }
        Ok(None) => Err((StatusCode::NOT_FOUND, "Pasaporte no encontrado".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn passport_redeem_handler(
    State(state): State<AppState>,
    Json(payload): Json<PassportRedeemRequest>,
) -> Result<Json<db::Passport>, (StatusCode, String)> {
    let prizes = get_prizes_list();
    let Some(prize) = prizes.into_iter().find(|p| p.id == payload.prize_id) else {
        return Err((StatusCode::NOT_FOUND, "Premio no encontrado".into()));
    };

    match state.db.redeem_prize_for_passport(
        &payload.passport_id,
        &payload.prize_id,
        prize.cost as i64,
    ) {
        Ok(Ok(p)) => {
            state.tickets_redeemed.fetch_add(1, Ordering::Relaxed);
            let _ = state
                .db
                .evaluate_and_unlock_achievements(&payload.passport_id);
            let announcement = serde_json::json!({
                "type": "prize_redeemed",
                "nickname": p.nickname,
                "prize_id": prize.id,
                "prize_name": prize.name,
            });
            let _ = state.tx.send(announcement.to_string());
            Ok(Json(p))
        }
        Ok(Err(msg)) => Err((StatusCode::BAD_REQUEST, msg.into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn create_mesa_handler(
    State(state): State<AppState>,
    Json(payload): Json<CreateMesaRequest>,
) -> Result<Json<db::MesaState>, (StatusCode, String)> {
    let mesa = state
        .db
        .create_mesa(
            &payload.name,
            &payload.passport_id,
            &payload.nickname,
            &payload.avatar,
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(mesa))
}

async fn get_mesa_handler(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<db::MesaState>, StatusCode> {
    match state.db.get_mesa(&code) {
        Ok(Some(m)) => Ok(Json(m)),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn join_mesa_handler(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Json(payload): Json<JoinMesaRequest>,
) -> Result<Json<db::MesaState>, (StatusCode, String)> {
    match state.db.join_mesa(
        &code,
        &payload.passport_id,
        &payload.nickname,
        &payload.avatar,
    ) {
        Ok(Some(m)) => {
            let msg = serde_json::json!({
                "type": "mesa_update",
                "code": m.code,
                "joined_nickname": payload.nickname,
            });
            let _ = state.tx.send(msg.to_string());
            Ok(Json(m))
        }
        Ok(None) => Err((StatusCode::NOT_FOUND, "Mesa no encontrada".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn vote_mesa_handler(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Json(payload): Json<VoteMesaRequest>,
) -> Result<Json<db::MesaState>, (StatusCode, String)> {
    if !VALID_GAME_IDS.contains(&payload.game_id.as_str()) {
        return Err((StatusCode::BAD_REQUEST, "Juego no válido".into()));
    }
    match state
        .db
        .vote_mesa_game(&code, &payload.passport_id, &payload.game_id)
    {
        Ok(Some(m)) => {
            let msg = serde_json::json!({ "type": "mesa_update", "code": m.code });
            let _ = state.tx.send(msg.to_string());
            Ok(Json(m))
        }
        Ok(None) => Err((StatusCode::NOT_FOUND, "Mesa no encontrada".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn launch_mesa_handler(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Json(payload): Json<LaunchMesaRequest>,
) -> Result<Json<db::MesaState>, (StatusCode, String)> {
    if !VALID_GAME_IDS.contains(&payload.game_id.as_str()) {
        return Err((StatusCode::BAD_REQUEST, "Juego no válido".into()));
    }

    let existing = match state.db.get_mesa(&code) {
        Ok(Some(m)) => m,
        Ok(None) => return Err((StatusCode::NOT_FOUND, "Mesa no encontrada".into())),
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    };

    if existing.host_passport_id != payload.passport_id {
        return Err((
            StatusCode::FORBIDDEN,
            "Solo el anfitrión puede iniciar una nueva partida".into(),
        ));
    }

    let clean_room_code = payload
        .room_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let clean_room_url = payload
        .room_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let auto_generated_code;
    let effective_room_code = if clean_room_code.is_none() && clean_room_url.is_none() {
        auto_generated_code = db::generate_mesa_code();
        Some(auto_generated_code.as_str())
    } else {
        clean_room_code
    };

    if let Some(url) = clean_room_url {
        let valid_scheme = url.starts_with("https://")
            || url.starts_with("http://localhost")
            || url.starts_with("http://127.0.0.1");
        if !valid_scheme {
            return Err((
                StatusCode::BAD_REQUEST,
                "El enlace de la sala debe comenzar con https://".into(),
            ));
        }
    }

    match state
        .db
        .launch_mesa_game(&code, &payload.game_id, effective_room_code, clean_room_url)
    {
        Ok(Some(m)) => {
            let msg = serde_json::json!({
                "type": "mesa_launch",
                "code": m.code,
                "game_id": m.active_game_id,
                "room_code": m.active_room_code,
                "room_url": m.active_room_url,
            });
            let _ = state.tx.send(msg.to_string());
            Ok(Json(m))
        }
        Ok(None) => Err((StatusCode::NOT_FOUND, "Mesa no encontrada".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn favorite_mesa_handler(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Json(payload): Json<FavoriteMesaRequest>,
) -> Result<Json<db::MesaState>, (StatusCode, String)> {
    if !VALID_GAME_IDS.contains(&payload.game_id.as_str()) {
        return Err((StatusCode::BAD_REQUEST, "Juego no válido".into()));
    }
    match state.db.toggle_mesa_favorite(&code, &payload.game_id) {
        Ok(Some(m)) => {
            let msg = serde_json::json!({ "type": "mesa_update", "code": m.code });
            let _ = state.tx.send(msg.to_string());
            Ok(Json(m))
        }
        Ok(None) => Err((StatusCode::NOT_FOUND, "Mesa no encontrada".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn global_leaderboard_handler(
    State(state): State<AppState>,
) -> Result<Json<Vec<db::LeaderboardEntry>>, (StatusCode, String)> {
    state
        .db
        .get_global_leaderboard(20)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn game_leaderboard_handler(
    State(state): State<AppState>,
    axum::extract::Path(game_id): axum::extract::Path<String>,
) -> Result<Json<Vec<db::GameLeaderboardEntry>>, (StatusCode, String)> {
    state
        .db
        .get_game_leaderboard(&game_id, 20)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(socket: WebSocket, state: AppState) {
    let (mut sender, mut receiver) = socket.split();
    state.visitors_count.fetch_add(1, Ordering::Relaxed);

    let mut rx = state.tx.subscribe();

    // Welcome message to this client
    let welcome = serde_json::json!({
        "type": "welcome",
        "message": "¡Bienvenido a La Feria Virtual Mexicana!",
        "active_visitors": state.visitors_count.load(Ordering::Relaxed),
    });
    if sender
        .send(Message::Text(welcome.to_string().into()))
        .await
        .is_err()
    {
        state.visitors_count.fetch_sub(1, Ordering::Relaxed);
        return;
    }

    // Broadcast new visitor to everyone
    let join_announcement = serde_json::json!({
        "type": "visitor_joined",
        "active_visitors": state.visitors_count.load(Ordering::Relaxed),
    });
    let _ = state.tx.send(join_announcement.to_string());

    // Task for forwarding broadcast messages to client
    let mut send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    // Task for receiving client messages (e.g. shouts, clicks)
    let tx_clone = state.tx.clone();
    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            if let Message::Text(text) = msg {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                    if val.get("type").and_then(|t| t.as_str()) == Some("shout") {
                        if let Some(shout_text) = val.get("text").and_then(|t| t.as_str()) {
                            let clean: String = shout_text.trim().chars().take(200).collect();
                            if !clean.is_empty() {
                                let broadcast_msg = serde_json::json!({
                                    "type": "fair_shout",
                                    "text": clean,
                                });
                                let _ = tx_clone.send(broadcast_msg.to_string());
                            }
                        }
                    }
                }
            }
        }
    });

    // Wait until either task ends
    tokio::select! {
        _ = (&mut send_task) => recv_task.abort(),
        _ = (&mut recv_task) => send_task.abort(),
    };

    state.visitors_count.fetch_sub(1, Ordering::Relaxed);
    let leave_announcement = serde_json::json!({
        "type": "visitor_left",
        "active_visitors": state.visitors_count.load(Ordering::Relaxed),
    });
    let _ = state.tx.send(leave_announcement.to_string());
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            eprintln!("⚠️ Advertencia: Error en manejador Ctrl+C: {}", e);
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(e) => {
                eprintln!("⚠️ Advertencia: Error en manejador SIGTERM: {}", e);
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            println!("🛑 Señal Ctrl+C recibida. Iniciando apagado ordenado de La Feria...");
        },
        _ = terminate => {
            println!("🛑 Señal SIGTERM recibida de Render/Docker. Iniciando apagado ordenado...");
        },
    }
}

#[tokio::main]
async fn main() {
    // Inicializar logging estructurado para producción
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "la_feria=info,tower_http=info".into()),
        )
        .init();

    let port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(3000);

    let default_db_path = if std::path::Path::new("/data").is_dir() {
        "/data/feria.db".to_string()
    } else {
        "./feria.db".to_string()
    };
    let db_path = std::env::var("DATABASE_PATH").unwrap_or(default_db_path);

    let db = match Database::new(&db_path) {
        Ok(db) => {
            println!("✅ Base de datos SQLite WAL inicializada en: {}", db_path);
            db
        }
        Err(e) => {
            eprintln!(
                "⚠️ Advertencia: No se pudo abrir SQLite en '{}': {}. Probando fallback './feria.db'...",
                db_path, e
            );
            match Database::new("./feria.db") {
                Ok(db) => {
                    println!("✅ Base de datos SQLite WAL inicializada en fallback: ./feria.db");
                    db
                }
                Err(e2) => {
                    eprintln!(
                        "⚠️ Advertencia: Falló './feria.db': {}. Probando '/tmp/feria.db'...",
                        e2
                    );
                    match Database::new("/tmp/feria.db") {
                        Ok(db) => {
                            println!("✅ Base de datos SQLite WAL inicializada en /tmp/feria.db");
                            db
                        }
                        Err(e3) => {
                            eprintln!(
                                "⚠️ Advertencia: Falló '/tmp/feria.db': {}. Usando base de datos en memoria...",
                                e3
                            );
                            Database::new_in_memory().expect(
                                "Error crítico: no se pudo inicializar base de datos en memoria",
                            )
                        }
                    }
                }
            }
        }
    };

    let (tx, _rx) = broadcast::channel(128);
    let state = AppState {
        visitors_count: Arc::new(AtomicUsize::new(0)),
        tickets_redeemed: Arc::new(AtomicUsize::new(0)),
        tx,
        start_time: Instant::now(),
        db,
        reward_rate_limits: Arc::new(Mutex::new(HashMap::new())),
        pin_login_attempts: Arc::new(Mutex::new(HashMap::new())),
    };

    let app = app_router(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!(
        "🎪 Servidor de La Feria corriendo en Rust (Axum + Tokio + SQLite WAL) en http://{}",
        addr
    );

    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("❌ Error crítico al enlazar el puerto {}: {}", addr, e);
            std::process::exit(1);
        }
    };

    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        eprintln!("❌ Servidor de La Feria terminó con error: {}", e);
    } else {
        println!("✓ Servidor de La Feria apagado ordenadamente.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;
    use tower::ServiceExt;

    fn test_state() -> AppState {
        let (tx, _) = broadcast::channel(16);
        let db = Database::new_in_memory().unwrap();
        AppState {
            visitors_count: Arc::new(AtomicUsize::new(0)),
            tickets_redeemed: Arc::new(AtomicUsize::new(0)),
            tx,
            start_time: Instant::now(),
            db,
            reward_rate_limits: Arc::new(Mutex::new(HashMap::new())),
            pin_login_attempts: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    #[tokio::test]
    async fn test_health_endpoint() {
        let app = app_router(test_state());

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_ready_endpoint() {
        let app = app_router(test_state());

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/ready")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_catalog_endpoint() {
        let app = app_router(test_state());

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/games")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_passport_and_rewards_flow() {
        let app = app_router(test_state());

        // 1. Create quick guest passport
        let req_body = serde_json::json!({
            "nickname": "CharroTest",
            "avatar": "🤼"
        });

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/passport/quick")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(req_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(response.into_body(), 1024 * 16)
            .await
            .unwrap();
        let passport: db::Passport = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(passport.nickname, "CharroTest");
        assert_eq!(passport.coins, 50);

        // 2. Award rewards
        let award_body = serde_json::json!({
            "passport_id": passport.id,
            "game_id": "rayuela",
            "coins": 20,
            "tickets": 3,
            "score": 100,
            "note": "Tiro perfecto en la raya"
        });

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/rewards/award")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(award_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(response.into_body(), 1024 * 16)
            .await
            .unwrap();
        let updated: db::Passport = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(updated.coins, 70);
        assert_eq!(updated.tickets, 8);

        // 3. Leaderboard
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/leaderboard")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(response.into_body(), 1024 * 16)
            .await
            .unwrap();
        let leaderboard: Vec<db::LeaderboardEntry> = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(leaderboard.len(), 1);
        assert_eq!(leaderboard[0].nickname, "CharroTest");
    }

    #[tokio::test]
    async fn test_profile_update_and_self_healing_pin() {
        let app = app_router(test_state());

        // 1. Update/upsert a guest profile that was not previously registered
        let update_body = serde_json::json!({
            "id": "guest_external_999",
            "nickname": "TigreDeLaFeria",
            "avatar": "🐯"
        });

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/passport/profile")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(update_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(response.into_body(), 1024 * 16)
            .await
            .unwrap();
        let passport: db::Passport = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(passport.id, "guest_external_999");
        assert_eq!(passport.nickname, "TigreDeLaFeria");
        assert_eq!(passport.avatar, "🐯");

        // 2. Set pin on newly upserted profile
        let pin_body = serde_json::json!({
            "id": "guest_external_999",
            "pin": "1234"
        });

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/passport/pin")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(pin_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        // 3. Set pin on a completely new unregistered id (self-healing)
        let fresh_pin_body = serde_json::json!({
            "id": "brand_new_id_123",
            "pin": "5678"
        });

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/passport/pin")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(fresh_pin_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_launch_token_security_and_legacy_redeem() {
        let app = app_router(test_state());

        // Legacy /api/redeem should return 410 Gone
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/redeem")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({ "prize_id": "puerquito", "user_tickets": 999 })
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::GONE);

        // Create passport
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/passport/quick")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({ "nickname": "Elena", "avatar": "👑" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 16)
            .await
            .unwrap();
        let passport: db::Passport = serde_json::from_slice(&bytes).unwrap();

        // Mint launch token for loteria
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/launch-token")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "passport_id": passport.id,
                            "game_id": "loteria"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 16)
            .await
            .unwrap();
        let tok_json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let token = tok_json["token"].as_str().unwrap().to_string();

        // Invalid token rejected with 401
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/rewards/award")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "launch_token": "flt_bad_token",
                            "game_id": "loteria",
                            "coins": 50,
                            "tickets": 2,
                            "score": 100
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // Valid token awards rewards and clamps excessive values
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/rewards/award")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "launch_token": token,
                            "game_id": "loteria",
                            "coins": 99999,
                            "tickets": 9999,
                            "score": 500
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 16)
            .await
            .unwrap();
        let updated: db::Passport = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(updated.coins, 50 + 150); // clamped to 150
        assert_eq!(updated.tickets, 5 + 10); // clamped to 10
    }

    #[tokio::test]
    async fn test_mesa_and_challenges_api_flow() {
        let app = app_router(test_state());

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/passport/quick")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({ "nickname": "Papa", "avatar": "🤠" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let p: db::Passport = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), 1024 * 16)
                .await
                .unwrap(),
        )
        .unwrap();

        // Create Mesa Familiar
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/mesa/create")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "name": "Navidad Familia",
                            "passport_id": p.id,
                            "nickname": p.nickname,
                            "avatar": p.avatar
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let mesa: db::MesaState = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), 1024 * 16)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(mesa.name, "Navidad Familia");

        // Vote
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/mesa/{}/vote", mesa.code))
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "passport_id": p.id,
                            "game_id": "loteria"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Award a play in loteria tied to mesa
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/rewards/award")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "passport_id": p.id,
                            "game_id": "loteria",
                            "mesa_code": mesa.code,
                            "coins": 30,
                            "tickets": 2,
                            "score": 100
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Verify progress & claim daily_play_1
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/passport/{}/progress", p.id))
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let prog: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), 1024 * 16)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(prog["challenges"][0]["id"], "daily_play_1");
        assert_eq!(prog["challenges"][0]["can_claim"], true);

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/challenges/claim")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "passport_id": p.id,
                            "challenge_id": "daily_play_1"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_mini_feria_daily_cap() {
        let app = app_router(test_state());

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/passport/quick")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({ "nickname": "Caniquero", "avatar": "🔮" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let p: db::Passport = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), 1024 * 16)
                .await
                .unwrap(),
        )
        .unwrap();

        for i in 0..MINI_FERIA_DAILY_LIMIT {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/rewards/award")
                        .header("content-type", "application/json")
                        .body(axum::body::Body::from(
                            serde_json::json!({
                                "passport_id": p.id,
                                "game_id": "mini_feria",
                                "coins": 10,
                                "tickets": 1,
                                "score": 10
                            })
                            .to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "drop {} should succeed", i);
        }

        // 6th drop must be rejected with 429
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/rewards/award")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "passport_id": p.id,
                            "game_id": "mini_feria",
                            "coins": 10,
                            "tickets": 1,
                            "score": 10
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);

        // Progress should report 5/5 plays and allow claiming daily_mini_2
        let resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/passport/{}/progress", p.id))
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let prog: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), 1024 * 16)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(prog["mini_feria_today_plays"], 5);
        assert_eq!(prog["mini_feria_daily_limit"], 5);
    }

    #[tokio::test]
    async fn test_mesa_host_only_launch_requires_room() {
        let app = app_router(test_state());

        let create_passport = |nick: &str| {
            let app = app.clone();
            let nick = nick.to_string();
            async move {
                let resp = app
                    .oneshot(
                        Request::builder()
                            .method("POST")
                            .uri("/api/passport/quick")
                            .header("content-type", "application/json")
                            .body(axum::body::Body::from(
                                serde_json::json!({ "nickname": nick, "avatar": "👑" }).to_string(),
                            ))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 16)
                    .await
                    .unwrap();
                serde_json::from_slice::<db::Passport>(&bytes).unwrap()
            }
        };

        let host = create_passport("Anfitrion").await;
        let guest = create_passport("Invitado").await;

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/mesa/create")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "name": "Navidad",
                            "passport_id": host.id,
                            "nickname": host.nickname,
                            "avatar": host.avatar
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let mesa: db::MesaState = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), 1024 * 16)
                .await
                .unwrap(),
        )
        .unwrap();

        // Guest cannot launch (403 Forbidden)
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/mesa/{}/launch", mesa.code))
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "passport_id": guest.id,
                            "game_id": "loteria",
                            "room_code": "ABC123"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);

        // Host without room_code or room_url auto-generates a 6-char uppercase code (200 OK)
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/mesa/{}/launch", mesa.code))
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "passport_id": host.id,
                            "game_id": "loteria"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let auto_launched: db::MesaState = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), 1024 * 16)
                .await
                .unwrap(),
        )
        .unwrap();
        let gen_code = auto_launched
            .active_room_code
            .expect("auto-generated room code");
        assert_eq!(gen_code.len(), 6);
        assert!(gen_code
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));

        // Host with javascript: URL rejected (400 Bad Request)
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/mesa/{}/launch", mesa.code))
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "passport_id": host.id,
                            "game_id": "loteria",
                            "room_url": "javascript:alert(1)"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // Host with valid room_url succeeds (200 OK)
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/mesa/{}/launch", mesa.code))
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "passport_id": host.id,
                            "game_id": "loteria",
                            "room_url": "https://loteria-zhet.onrender.com/?room=NAVIDAD"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let updated: db::MesaState = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), 1024 * 16)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(updated.active_game_id.as_deref(), Some("loteria"));
        assert_eq!(
            updated.active_room_url.as_deref(),
            Some("https://loteria-zhet.onrender.com/?room=NAVIDAD")
        );
    }
}
