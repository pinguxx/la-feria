use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Passport {
    pub id: String,
    pub nickname: String,
    pub avatar: String,
    pub has_pin: bool,
    pub coins: i64,
    pub tickets: i64,
    pub total_earned_coins: i64,
    pub total_earned_tickets: i64,
    pub games_played: i64,
    pub created_at: i64,
    pub last_active: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaderboardEntry {
    pub rank: usize,
    pub passport_id: String,
    pub nickname: String,
    pub avatar: String,
    pub coins: i64,
    pub tickets: i64,
    pub games_played: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameLeaderboardEntry {
    pub rank: usize,
    pub passport_id: String,
    pub nickname: String,
    pub avatar: String,
    pub high_score: i64,
    pub times_played: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MesaMember {
    pub passport_id: String,
    pub nickname: String,
    pub avatar: String,
    pub points: i64,
    pub wins: i64,
    pub joined_at: i64,
    pub last_seen: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MesaState {
    pub code: String,
    pub name: String,
    pub host_passport_id: String,
    pub active_game_id: Option<String>,
    pub active_room_code: Option<String>,
    pub active_room_url: Option<String>,
    pub favorite_games: Vec<String>,
    pub members: Vec<MesaMember>,
    pub votes: HashMap<String, usize>,
    pub created_at: i64,
    pub last_active: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnlockedAchievement {
    pub achievement_id: String,
    pub unlocked_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassportProgress {
    pub redeemed_prizes: HashMap<String, i64>,
    pub achievements: Vec<UnlockedAchievement>,
    pub games_played_ids: Vec<String>,
    pub today_total: i64,
    pub today_by_game: HashMap<String, i64>,
    pub week_by_game: HashMap<String, i64>,
    pub week_total: i64,
    pub claimed_challenges: Vec<String>,
    pub day_key: String,
    pub week_key: String,
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

pub fn current_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn current_day_key(ts: i64) -> String {
    format!("d{}", ts.div_euclid(86_400))
}

pub fn current_week_key(ts: i64) -> String {
    format!("w{}", ts.div_euclid(86_400 * 7))
}

pub fn generate_mesa_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let bytes = *Uuid::new_v4().as_bytes();
    (0..6)
        .map(|i| ALPHABET[bytes[i] as usize % ALPHABET.len()] as char)
        .collect()
}

fn hash_pin(pin: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"feria_salt_v1_");
    hasher.update(pin.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect()
}

impl Database {
    pub fn new(path: &str) -> Result<Self, rusqlite::Error> {
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let conn = Connection::open(path)?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn new_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();

        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS passports (
                id TEXT PRIMARY KEY,
                nickname TEXT NOT NULL,
                avatar TEXT NOT NULL,
                pin_hash TEXT,
                coins INTEGER NOT NULL DEFAULT 50,
                tickets INTEGER NOT NULL DEFAULT 5,
                total_earned_coins INTEGER NOT NULL DEFAULT 50,
                total_earned_tickets INTEGER NOT NULL DEFAULT 5,
                games_played INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                last_active INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS rewards_history (
                id TEXT PRIMARY KEY,
                passport_id TEXT NOT NULL,
                game_id TEXT NOT NULL,
                coins_earned INTEGER NOT NULL,
                tickets_earned INTEGER NOT NULL,
                score INTEGER NOT NULL DEFAULT 0,
                note TEXT,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (passport_id) REFERENCES passports(id)
            );

            CREATE TABLE IF NOT EXISTS redeemed_prizes (
                id TEXT PRIMARY KEY,
                passport_id TEXT NOT NULL,
                prize_id TEXT NOT NULL,
                cost INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (passport_id) REFERENCES passports(id)
            );

            CREATE INDEX IF NOT EXISTS idx_passports_coins ON passports(coins DESC);
            CREATE INDEX IF NOT EXISTS idx_rewards_game ON rewards_history(game_id, score DESC);
            CREATE INDEX IF NOT EXISTS idx_rewards_player ON rewards_history(passport_id);

            CREATE TABLE IF NOT EXISTS launch_tokens (
                token TEXT PRIMARY KEY,
                passport_id TEXT NOT NULL,
                game_id TEXT NOT NULL,
                mesa_code TEXT,
                expires_at INTEGER NOT NULL,
                uses INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (passport_id) REFERENCES passports(id)
            );
            CREATE INDEX IF NOT EXISTS idx_launch_tokens_expires ON launch_tokens(expires_at);

            CREATE TABLE IF NOT EXISTS mesas (
                code TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                host_passport_id TEXT NOT NULL,
                active_game_id TEXT,
                active_room_code TEXT,
                active_room_url TEXT,
                favorite_games TEXT NOT NULL DEFAULT '[]',
                created_at INTEGER NOT NULL,
                last_active INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS mesa_members (
                mesa_code TEXT NOT NULL,
                passport_id TEXT NOT NULL,
                nickname TEXT NOT NULL,
                avatar TEXT NOT NULL,
                points INTEGER NOT NULL DEFAULT 0,
                wins INTEGER NOT NULL DEFAULT 0,
                joined_at INTEGER NOT NULL,
                last_seen INTEGER NOT NULL,
                PRIMARY KEY (mesa_code, passport_id),
                FOREIGN KEY (mesa_code) REFERENCES mesas(code)
            );

            CREATE TABLE IF NOT EXISTS mesa_votes (
                mesa_code TEXT NOT NULL,
                passport_id TEXT NOT NULL,
                game_id TEXT NOT NULL,
                PRIMARY KEY (mesa_code, passport_id),
                FOREIGN KEY (mesa_code) REFERENCES mesas(code)
            );

            CREATE TABLE IF NOT EXISTS passport_achievements (
                passport_id TEXT NOT NULL,
                achievement_id TEXT NOT NULL,
                unlocked_at INTEGER NOT NULL,
                PRIMARY KEY (passport_id, achievement_id),
                FOREIGN KEY (passport_id) REFERENCES passports(id)
            );

            CREATE TABLE IF NOT EXISTS challenge_claims (
                passport_id TEXT NOT NULL,
                challenge_id TEXT NOT NULL,
                period_key TEXT NOT NULL,
                claimed_at INTEGER NOT NULL,
                PRIMARY KEY (passport_id, challenge_id, period_key),
                FOREIGN KEY (passport_id) REFERENCES passports(id)
            );
            "#,
        )?;

        Ok(())
    }

    pub fn create_guest_passport(
        &self,
        nickname: &str,
        avatar: &str,
    ) -> Result<Passport, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let id = Uuid::new_v4().to_string();
        let now = current_timestamp();

        let clean_nick = if nickname.trim().is_empty() {
            "Marchante Feliz".to_string()
        } else {
            nickname.trim().chars().take(24).collect()
        };

        let clean_avatar = if avatar.trim().is_empty() {
            "🤼".to_string()
        } else {
            avatar.trim().to_string()
        };

        conn.execute(
            r#"
            INSERT INTO passports (id, nickname, avatar, pin_hash, coins, tickets, total_earned_coins, total_earned_tickets, games_played, created_at, last_active)
            VALUES (?1, ?2, ?3, NULL, 50, 5, 50, 5, 0, ?4, ?4)
            "#,
            params![id, clean_nick, clean_avatar, now],
        )?;

        Ok(Passport {
            id,
            nickname: clean_nick,
            avatar: clean_avatar,
            has_pin: false,
            coins: 50,
            tickets: 5,
            total_earned_coins: 50,
            total_earned_tickets: 5,
            games_played: 0,
            created_at: now,
            last_active: now,
        })
    }

    pub fn get_passport(&self, id: &str) -> Result<Option<Passport>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            r#"
            SELECT id, nickname, avatar, (pin_hash IS NOT NULL) AS has_pin, coins, tickets, total_earned_coins, total_earned_tickets, games_played, created_at, last_active
            FROM passports
            WHERE id = ?1
            "#,
        )?;

        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(Passport {
                id: row.get(0)?,
                nickname: row.get(1)?,
                avatar: row.get(2)?,
                has_pin: row.get(3)?,
                coins: row.get(4)?,
                tickets: row.get(5)?,
                total_earned_coins: row.get(6)?,
                total_earned_tickets: row.get(7)?,
                games_played: row.get(8)?,
                created_at: row.get(9)?,
                last_active: row.get(10)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn upsert_profile(
        &self,
        id: &str,
        nickname: &str,
        avatar: &str,
    ) -> Result<Passport, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let now = current_timestamp();
        let clean_nick = if nickname.trim().is_empty() {
            "Marchante".to_string()
        } else {
            nickname.trim().chars().take(24).collect()
        };
        let clean_avatar = if avatar.trim().is_empty() {
            "🤼".to_string()
        } else {
            avatar.trim().to_string()
        };

        let updated = conn.execute(
            r#"
            UPDATE passports
            SET nickname = ?1, avatar = ?2, last_active = ?3
            WHERE id = ?4
            "#,
            params![clean_nick, clean_avatar, now, id],
        )?;

        if updated == 0 {
            let _ = conn.execute(
                r#"
                INSERT INTO passports (id, nickname, avatar, pin_hash, coins, tickets, total_earned_coins, total_earned_tickets, games_played, created_at, last_active)
                VALUES (?1, ?2, ?3, NULL, 50, 5, 50, 5, 0, ?4, ?4)
                "#,
                params![id, clean_nick, clean_avatar, now],
            );
        }

        drop(conn);
        Ok(self.get_passport(id)?.unwrap_or_else(|| Passport {
            id: id.to_string(),
            nickname: clean_nick,
            avatar: clean_avatar,
            has_pin: false,
            coins: 50,
            tickets: 5,
            total_earned_coins: 50,
            total_earned_tickets: 5,
            games_played: 0,
            created_at: now,
            last_active: now,
        }))
    }

    pub fn set_pin(&self, id: &str, pin: &str) -> Result<bool, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let hashed = hash_pin(pin);
        let now = current_timestamp();

        let updated = conn.execute(
            r#"
            UPDATE passports
            SET pin_hash = ?1, last_active = ?2
            WHERE id = ?3
            "#,
            params![hashed, now, id],
        )?;

        if updated == 0 {
            // Auto-crear pasaporte si venía de localStorage o instancia previa
            let _ = conn.execute(
                r#"
                INSERT INTO passports (id, nickname, avatar, pin_hash, coins, tickets, total_earned_coins, total_earned_tickets, games_played, created_at, last_active)
                VALUES (?1, 'Marchante', '🤼', ?2, 50, 5, 50, 5, 0, ?3, ?3)
                "#,
                params![id, hashed, now],
            );
        }

        Ok(true)
    }

    pub fn login_with_pin(
        &self,
        nickname: &str,
        pin: &str,
    ) -> Result<Option<Passport>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let hashed = hash_pin(pin);
        let now = current_timestamp();

        let mut stmt = conn.prepare(
            r#"
            SELECT id, nickname, avatar, 1 AS has_pin, coins, tickets, total_earned_coins, total_earned_tickets, games_played, created_at, last_active
            FROM passports
            WHERE LOWER(nickname) = LOWER(?1) AND pin_hash = ?2
            LIMIT 1
            "#,
        )?;

        let mut rows = stmt.query(params![nickname.trim(), hashed])?;
        if let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            conn.execute(
                "UPDATE passports SET last_active = ?1 WHERE id = ?2",
                params![now, id],
            )?;

            Ok(Some(Passport {
                id,
                nickname: row.get(1)?,
                avatar: row.get(2)?,
                has_pin: true,
                coins: row.get(4)?,
                tickets: row.get(5)?,
                total_earned_coins: row.get(6)?,
                total_earned_tickets: row.get(7)?,
                games_played: row.get(8)?,
                created_at: row.get(9)?,
                last_active: now,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn award_rewards(
        &self,
        passport_id: &str,
        game_id: &str,
        coins: i64,
        tickets: i64,
        score: i64,
        note: Option<&str>,
    ) -> Result<Option<Passport>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let now = current_timestamp();
        let reward_id = Uuid::new_v4().to_string();

        let updated = conn.execute(
            r#"
            UPDATE passports
            SET coins = coins + ?1,
                tickets = tickets + ?2,
                total_earned_coins = total_earned_coins + ?1,
                total_earned_tickets = total_earned_tickets + ?2,
                games_played = games_played + 1,
                last_active = ?3
            WHERE id = ?4
            "#,
            params![coins.max(0), tickets.max(0), now, passport_id],
        )?;

        if updated == 0 {
            return Ok(None);
        }

        let safe_coins = coins.max(0);
        let safe_tickets = tickets.max(0);
        conn.execute(
            r#"
            INSERT INTO rewards_history (id, passport_id, game_id, coins_earned, tickets_earned, score, note, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
            params![reward_id, passport_id, game_id, safe_coins, safe_tickets, score, note, now],
        )?;

        drop(conn);
        self.get_passport(passport_id)
    }

    pub fn redeem_prize_for_passport(
        &self,
        passport_id: &str,
        prize_id: &str,
        cost: i64,
    ) -> Result<Result<Passport, &'static str>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let current_tickets: Option<i64> = conn
            .query_row(
                "SELECT tickets FROM passports WHERE id = ?1",
                params![passport_id],
                |row| row.get(0),
            )
            .ok();

        let Some(t) = current_tickets else {
            return Ok(Err("Pasaporte no encontrado"));
        };

        if t < cost {
            return Ok(Err("Boletos insuficientes"));
        }

        let now = current_timestamp();
        let redeem_id = Uuid::new_v4().to_string();

        conn.execute(
            "UPDATE passports SET tickets = tickets - ?1, last_active = ?2 WHERE id = ?3",
            params![cost, now, passport_id],
        )?;

        conn.execute(
            r#"
            INSERT INTO redeemed_prizes (id, passport_id, prize_id, cost, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            "#,
            params![redeem_id, passport_id, prize_id, cost, now],
        )?;

        drop(conn);
        let updated = self.get_passport(passport_id)?.unwrap();
        Ok(Ok(updated))
    }

    pub fn get_global_leaderboard(
        &self,
        limit: usize,
    ) -> Result<Vec<LeaderboardEntry>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            r#"
            SELECT id, nickname, avatar, coins, tickets, games_played
            FROM passports
            ORDER BY coins DESC, tickets DESC, games_played DESC
            LIMIT ?1
            "#,
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })?;

        let mut list = Vec::new();
        for (i, row) in rows.enumerate() {
            let (id, nick, avatar, coins, tickets, games) = row?;
            list.push(LeaderboardEntry {
                rank: i + 1,
                passport_id: id,
                nickname: nick,
                avatar,
                coins,
                tickets,
                games_played: games,
            });
        }

        Ok(list)
    }

    pub fn get_game_leaderboard(
        &self,
        game_id: &str,
        limit: usize,
    ) -> Result<Vec<GameLeaderboardEntry>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            r#"
            SELECT p.id, p.nickname, p.avatar, MAX(r.score) AS high_score, COUNT(r.id) AS times_played
            FROM rewards_history r
            JOIN passports p ON p.id = r.passport_id
            WHERE r.game_id = ?1
            GROUP BY p.id
            ORDER BY high_score DESC, times_played DESC
            LIMIT ?2
            "#,
        )?;

        let rows = stmt.query_map(params![game_id, limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;

        let mut list = Vec::new();
        for (i, row) in rows.enumerate() {
            let (id, nick, avatar, score, times) = row?;
            list.push(GameLeaderboardEntry {
                rank: i + 1,
                passport_id: id,
                nickname: nick,
                avatar,
                high_score: score,
                times_played: times,
            });
        }

        Ok(list)
    }

    pub fn create_launch_token(
        &self,
        passport_id: &str,
        game_id: &str,
        mesa_code: Option<&str>,
        ttl_secs: i64,
    ) -> Result<Option<(String, i64)>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT COUNT(1) FROM passports WHERE id = ?1",
            params![passport_id],
            |row| row.get(0),
        )?;
        if exists == 0 {
            return Ok(None);
        }

        let now = current_timestamp();
        let _ = conn.execute(
            "DELETE FROM launch_tokens WHERE expires_at < ?1",
            params![now],
        );

        let token = format!("flt_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let expires_at = now + ttl_secs.max(60);
        let clean_mesa = mesa_code
            .map(|c| c.trim().to_uppercase())
            .filter(|c| !c.is_empty());

        conn.execute(
            r#"
            INSERT INTO launch_tokens (token, passport_id, game_id, mesa_code, expires_at, uses)
            VALUES (?1, ?2, ?3, ?4, ?5, 0)
            "#,
            params![token, passport_id, game_id, clean_mesa, expires_at],
        )?;

        Ok(Some((token, expires_at)))
    }

    pub fn verify_launch_token(
        &self,
        token: &str,
        game_id: &str,
    ) -> Result<Option<(String, Option<String>)>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let now = current_timestamp();

        let mut stmt = conn.prepare(
            r#"
            SELECT passport_id, game_id, mesa_code, expires_at
            FROM launch_tokens
            WHERE token = ?1
            "#,
        )?;
        let mut rows = stmt.query(params![token])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };

        let passport_id: String = row.get(0)?;
        let token_game_id: String = row.get(1)?;
        let mesa_code: Option<String> = row.get(2)?;
        let expires_at: i64 = row.get(3)?;
        drop(rows);
        drop(stmt);

        if expires_at < now || (token_game_id != "*" && token_game_id != game_id) {
            return Ok(None);
        }

        let _ = conn.execute(
            "UPDATE launch_tokens SET uses = uses + 1 WHERE token = ?1",
            params![token],
        );

        Ok(Some((passport_id, mesa_code)))
    }

    pub fn create_mesa(
        &self,
        name: &str,
        host_passport_id: &str,
        host_nickname: &str,
        host_avatar: &str,
    ) -> Result<MesaState, rusqlite::Error> {
        let now = current_timestamp();
        let clean_name: String = if name.trim().is_empty() {
            "Mesa Familiar".to_string()
        } else {
            name.trim().chars().take(40).collect()
        };
        let clean_nick: String = if host_nickname.trim().is_empty() {
            "Anfitrión".to_string()
        } else {
            host_nickname.trim().chars().take(24).collect()
        };
        let clean_avatar = if host_avatar.trim().is_empty() {
            "🎪".to_string()
        } else {
            host_avatar.trim().chars().take(8).collect()
        };

        let mut code = generate_mesa_code();
        {
            let conn = self.conn.lock().unwrap();
            for _ in 0..5 {
                let taken: i64 = conn.query_row(
                    "SELECT COUNT(1) FROM mesas WHERE code = ?1",
                    params![code],
                    |row| row.get(0),
                )?;
                if taken == 0 {
                    break;
                }
                code = generate_mesa_code();
            }

            conn.execute(
                r#"
                INSERT INTO mesas (code, name, host_passport_id, favorite_games, created_at, last_active)
                VALUES (?1, ?2, ?3, '[]', ?4, ?4)
                "#,
                params![code, clean_name, host_passport_id, now],
            )?;

            conn.execute(
                r#"
                INSERT OR REPLACE INTO mesa_members (mesa_code, passport_id, nickname, avatar, points, wins, joined_at, last_seen)
                VALUES (?1, ?2, ?3, ?4, 0, 0, ?5, ?5)
                "#,
                params![code, host_passport_id, clean_nick, clean_avatar, now],
            )?;
        }

        let _ = self.evaluate_and_unlock_achievements(host_passport_id);
        Ok(self.get_mesa(&code)?.expect("mesa just inserted"))
    }

    pub fn get_mesa(&self, code: &str) -> Result<Option<MesaState>, rusqlite::Error> {
        let clean_code = code.trim().to_uppercase();
        let conn = self.conn.lock().unwrap();

        let mut stmt = conn.prepare(
            r#"
            SELECT code, name, host_passport_id, active_game_id, active_room_code, active_room_url, favorite_games, created_at, last_active
            FROM mesas
            WHERE code = ?1
            "#,
        )?;
        let mut rows = stmt.query(params![clean_code])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };

        let fav_raw: String = row.get(6)?;
        let favorite_games: Vec<String> = serde_json::from_str(&fav_raw).unwrap_or_default();

        let mut mesa = MesaState {
            code: row.get(0)?,
            name: row.get(1)?,
            host_passport_id: row.get(2)?,
            active_game_id: row.get(3)?,
            active_room_code: row.get(4)?,
            active_room_url: row.get(5)?,
            favorite_games,
            members: Vec::new(),
            votes: HashMap::new(),
            created_at: row.get(7)?,
            last_active: row.get(8)?,
        };
        drop(rows);
        drop(stmt);

        let mut mstmt = conn.prepare(
            r#"
            SELECT passport_id, nickname, avatar, points, wins, joined_at, last_seen
            FROM mesa_members
            WHERE mesa_code = ?1
            ORDER BY points DESC, wins DESC, joined_at ASC
            "#,
        )?;
        let mrows = mstmt.query_map(params![clean_code], |r| {
            Ok(MesaMember {
                passport_id: r.get(0)?,
                nickname: r.get(1)?,
                avatar: r.get(2)?,
                points: r.get(3)?,
                wins: r.get(4)?,
                joined_at: r.get(5)?,
                last_seen: r.get(6)?,
            })
        })?;
        for m in mrows {
            mesa.members.push(m?);
        }
        drop(mstmt);

        let mut vstmt = conn.prepare(
            r#"
            SELECT game_id, COUNT(1)
            FROM mesa_votes
            WHERE mesa_code = ?1
            GROUP BY game_id
            "#,
        )?;
        let vrows = vstmt.query_map(params![clean_code], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize))
        })?;
        for v in vrows {
            let (gid, count) = v?;
            mesa.votes.insert(gid, count);
        }

        Ok(Some(mesa))
    }

    pub fn join_mesa(
        &self,
        code: &str,
        passport_id: &str,
        nickname: &str,
        avatar: &str,
    ) -> Result<Option<MesaState>, rusqlite::Error> {
        let clean_code = code.trim().to_uppercase();
        let now = current_timestamp();
        let clean_nick: String = if nickname.trim().is_empty() {
            "Invitado".to_string()
        } else {
            nickname.trim().chars().take(24).collect()
        };
        let clean_avatar = if avatar.trim().is_empty() {
            "🤼".to_string()
        } else {
            avatar.trim().chars().take(8).collect()
        };

        {
            let conn = self.conn.lock().unwrap();
            let exists: i64 = conn.query_row(
                "SELECT COUNT(1) FROM mesas WHERE code = ?1",
                params![clean_code],
                |row| row.get(0),
            )?;
            if exists == 0 {
                return Ok(None);
            }

            let updated = conn.execute(
                r#"
                UPDATE mesa_members
                SET nickname = ?1, avatar = ?2, last_seen = ?3
                WHERE mesa_code = ?4 AND passport_id = ?5
                "#,
                params![clean_nick, clean_avatar, now, clean_code, passport_id],
            )?;
            if updated == 0 {
                conn.execute(
                    r#"
                    INSERT INTO mesa_members (mesa_code, passport_id, nickname, avatar, points, wins, joined_at, last_seen)
                    VALUES (?1, ?2, ?3, ?4, 0, 0, ?5, ?5)
                    "#,
                    params![clean_code, passport_id, clean_nick, clean_avatar, now],
                )?;
            }
            conn.execute(
                "UPDATE mesas SET last_active = ?1 WHERE code = ?2",
                params![now, clean_code],
            )?;
        }

        let _ = self.evaluate_and_unlock_achievements(passport_id);
        self.get_mesa(&clean_code)
    }

    pub fn vote_mesa_game(
        &self,
        code: &str,
        passport_id: &str,
        game_id: &str,
    ) -> Result<Option<MesaState>, rusqlite::Error> {
        let clean_code = code.trim().to_uppercase();
        let now = current_timestamp();
        {
            let conn = self.conn.lock().unwrap();
            let exists: i64 = conn.query_row(
                "SELECT COUNT(1) FROM mesas WHERE code = ?1",
                params![clean_code],
                |row| row.get(0),
            )?;
            if exists == 0 {
                return Ok(None);
            }
            conn.execute(
                r#"
                INSERT OR REPLACE INTO mesa_votes (mesa_code, passport_id, game_id)
                VALUES (?1, ?2, ?3)
                "#,
                params![clean_code, passport_id, game_id],
            )?;
            conn.execute(
                "UPDATE mesas SET last_active = ?1 WHERE code = ?2",
                params![now, clean_code],
            )?;
        }
        self.get_mesa(&clean_code)
    }

    pub fn launch_mesa_game(
        &self,
        code: &str,
        game_id: &str,
        room_code: Option<&str>,
        room_url: Option<&str>,
    ) -> Result<Option<MesaState>, rusqlite::Error> {
        let clean_code = code.trim().to_uppercase();
        let now = current_timestamp();
        let clean_room = room_code
            .map(|r| r.trim().chars().take(24).collect::<String>())
            .filter(|r| !r.is_empty());
        let clean_url = room_url
            .map(|u| u.trim().chars().take(300).collect::<String>())
            .filter(|u| !u.is_empty());

        {
            let conn = self.conn.lock().unwrap();
            let updated = conn.execute(
                r#"
                UPDATE mesas
                SET active_game_id = ?1, active_room_code = ?2, active_room_url = ?3, last_active = ?4
                WHERE code = ?5
                "#,
                params![game_id, clean_room, clean_url, now, clean_code],
            )?;
            if updated == 0 {
                return Ok(None);
            }
            // Clear votes for the next round after a game is launched
            let _ = conn.execute(
                "DELETE FROM mesa_votes WHERE mesa_code = ?1",
                params![clean_code],
            );
        }
        self.get_mesa(&clean_code)
    }

    pub fn toggle_mesa_favorite(
        &self,
        code: &str,
        game_id: &str,
    ) -> Result<Option<MesaState>, rusqlite::Error> {
        let clean_code = code.trim().to_uppercase();
        let now = current_timestamp();
        {
            let conn = self.conn.lock().unwrap();
            let fav_raw: Option<String> = conn
                .query_row(
                    "SELECT favorite_games FROM mesas WHERE code = ?1",
                    params![clean_code],
                    |row| row.get(0),
                )
                .ok();
            let Some(raw) = fav_raw else {
                return Ok(None);
            };
            let mut favs: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
            if let Some(pos) = favs.iter().position(|g| g == game_id) {
                favs.remove(pos);
            } else {
                favs.push(game_id.to_string());
            }
            let updated_json = serde_json::to_string(&favs).unwrap_or_else(|_| "[]".into());
            conn.execute(
                "UPDATE mesas SET favorite_games = ?1, last_active = ?2 WHERE code = ?3",
                params![updated_json, now, clean_code],
            )?;
        }
        self.get_mesa(&clean_code)
    }

    pub fn add_mesa_points(
        &self,
        code: &str,
        passport_id: &str,
        points: i64,
        wins: i64,
    ) -> Result<bool, rusqlite::Error> {
        let clean_code = code.trim().to_uppercase();
        let now = current_timestamp();
        let conn = self.conn.lock().unwrap();
        let updated = conn.execute(
            r#"
            UPDATE mesa_members
            SET points = points + ?1, wins = wins + ?2, last_seen = ?3
            WHERE mesa_code = ?4 AND passport_id = ?5
            "#,
            params![points.max(0), wins.max(0), now, clean_code, passport_id],
        )?;
        if updated > 0 {
            let _ = conn.execute(
                "UPDATE mesas SET last_active = ?1 WHERE code = ?2",
                params![now, clean_code],
            );
        }
        Ok(updated > 0)
    }

    pub fn evaluate_and_unlock_achievements(
        &self,
        passport_id: &str,
    ) -> Result<Vec<String>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let now = current_timestamp();

        let stats: Option<(i64, i64)> = conn
            .query_row(
                "SELECT games_played, total_earned_coins FROM passports WHERE id = ?1",
                params![passport_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let Some((games_played, total_coins)) = stats else {
            return Ok(Vec::new());
        };

        let distinct_games: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT game_id) FROM rewards_history WHERE passport_id = ?1 AND game_id != 'mini_feria'",
            params![passport_id],
            |r| r.get(0),
        )?;
        let total_prizes: i64 = conn.query_row(
            "SELECT COUNT(1) FROM redeemed_prizes WHERE passport_id = ?1",
            params![passport_id],
            |r| r.get(0),
        )?;
        let distinct_prizes: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT prize_id) FROM redeemed_prizes WHERE passport_id = ?1",
            params![passport_id],
            |r| r.get(0),
        )?;
        let mesa_count: i64 = conn.query_row(
            "SELECT COUNT(1) FROM mesa_members WHERE passport_id = ?1",
            params![passport_id],
            |r| r.get(0),
        )?;

        let mut candidates = Vec::new();
        if games_played >= 1 {
            candidates.push("first_play");
        }
        if distinct_games >= 3 {
            candidates.push("explorer_3");
        }
        if distinct_games >= 8 {
            candidates.push("explorer_all");
        }
        if total_prizes >= 1 {
            candidates.push("first_prize");
        }
        if distinct_prizes >= 3 {
            candidates.push("collector_3");
        }
        if total_coins >= 500 {
            candidates.push("high_roller");
        }
        if mesa_count >= 1 {
            candidates.push("family_night");
        }

        let mut unlocked = Vec::new();
        for ach_id in candidates {
            let inserted = conn.execute(
                r#"
                INSERT OR IGNORE INTO passport_achievements (passport_id, achievement_id, unlocked_at)
                VALUES (?1, ?2, ?3)
                "#,
                params![passport_id, ach_id, now],
            )?;
            if inserted > 0 {
                unlocked.push(ach_id.to_string());
            }
        }

        Ok(unlocked)
    }

    pub fn count_today_game_plays(
        &self,
        passport_id: &str,
        game_id: &str,
    ) -> Result<i64, rusqlite::Error> {
        let day_start = current_timestamp().div_euclid(86_400) * 86_400;
        let conn = self.conn.lock().unwrap();
        let count: i64 = conn.query_row(
            "SELECT COUNT(1) FROM rewards_history WHERE passport_id = ?1 AND game_id = ?2 AND created_at >= ?3",
            params![passport_id, game_id, day_start],
            |r| r.get(0),
        )?;
        Ok(count)
    }

    pub fn get_passport_progress(
        &self,
        passport_id: &str,
    ) -> Result<PassportProgress, rusqlite::Error> {
        let now = current_timestamp();
        let day_key = current_day_key(now);
        let week_key = current_week_key(now);
        let day_start = now.div_euclid(86_400) * 86_400;
        let week_start = now.div_euclid(86_400 * 7) * (86_400 * 7);

        let conn = self.conn.lock().unwrap();

        let mut redeemed_prizes: HashMap<String, i64> = HashMap::new();
        let mut pstmt = conn.prepare(
            "SELECT prize_id, COUNT(1) FROM redeemed_prizes WHERE passport_id = ?1 GROUP BY prize_id",
        )?;
        let prows = pstmt.query_map(params![passport_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for p in prows {
            let (pid, cnt) = p?;
            redeemed_prizes.insert(pid, cnt);
        }
        drop(pstmt);

        let mut achievements = Vec::new();
        let mut astmt = conn.prepare(
            "SELECT achievement_id, unlocked_at FROM passport_achievements WHERE passport_id = ?1 ORDER BY unlocked_at ASC",
        )?;
        let arows = astmt.query_map(params![passport_id], |r| {
            Ok(UnlockedAchievement {
                achievement_id: r.get(0)?,
                unlocked_at: r.get(1)?,
            })
        })?;
        for a in arows {
            achievements.push(a?);
        }
        drop(astmt);

        let mut games_played_ids = Vec::new();
        let mut gstmt = conn.prepare(
            "SELECT DISTINCT game_id FROM rewards_history WHERE passport_id = ?1 AND game_id != 'mini_feria'",
        )?;
        let grows = gstmt.query_map(params![passport_id], |r| r.get::<_, String>(0))?;
        for g in grows {
            games_played_ids.push(g?);
        }
        drop(gstmt);

        let mut today_by_game: HashMap<String, i64> = HashMap::new();
        let mut today_total = 0i64;
        let mut dstmt = conn.prepare(
            "SELECT game_id, COUNT(1) FROM rewards_history WHERE passport_id = ?1 AND created_at >= ?2 GROUP BY game_id",
        )?;
        let drows = dstmt.query_map(params![passport_id, day_start], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for d in drows {
            let (gid, cnt) = d?;
            today_total += cnt;
            today_by_game.insert(gid, cnt);
        }
        drop(dstmt);

        let mut week_by_game: HashMap<String, i64> = HashMap::new();
        let mut week_total = 0i64;
        let mut wstmt = conn.prepare(
            "SELECT game_id, COUNT(1) FROM rewards_history WHERE passport_id = ?1 AND created_at >= ?2 GROUP BY game_id",
        )?;
        let wrows = wstmt.query_map(params![passport_id, week_start], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for w in wrows {
            let (gid, cnt) = w?;
            week_total += cnt;
            week_by_game.insert(gid, cnt);
        }
        drop(wstmt);

        let mut claimed_challenges = Vec::new();
        let mut cstmt = conn.prepare(
            "SELECT challenge_id FROM challenge_claims WHERE passport_id = ?1 AND (period_key = ?2 OR period_key = ?3)",
        )?;
        let crows = cstmt.query_map(params![passport_id, day_key, week_key], |r| {
            r.get::<_, String>(0)
        })?;
        for c in crows {
            claimed_challenges.push(c?);
        }

        Ok(PassportProgress {
            redeemed_prizes,
            achievements,
            games_played_ids,
            today_total,
            today_by_game,
            week_by_game,
            week_total,
            claimed_challenges,
            day_key,
            week_key,
        })
    }

    pub fn claim_challenge(
        &self,
        passport_id: &str,
        challenge_id: &str,
        period_key: &str,
        reward_coins: i64,
        reward_tickets: i64,
    ) -> Result<Result<Passport, &'static str>, rusqlite::Error> {
        let now = current_timestamp();
        {
            let conn = self.conn.lock().unwrap();
            let exists: i64 = conn.query_row(
                "SELECT COUNT(1) FROM passports WHERE id = ?1",
                params![passport_id],
                |r| r.get(0),
            )?;
            if exists == 0 {
                return Ok(Err("Pasaporte no encontrado"));
            }

            let inserted = conn.execute(
                r#"
                INSERT OR IGNORE INTO challenge_claims (passport_id, challenge_id, period_key, claimed_at)
                VALUES (?1, ?2, ?3, ?4)
                "#,
                params![passport_id, challenge_id, period_key, now],
            )?;
            if inserted == 0 {
                return Ok(Err("Reto ya reclamado en este periodo"));
            }

            conn.execute(
                r#"
                UPDATE passports
                SET coins = coins + ?1,
                    tickets = tickets + ?2,
                    total_earned_coins = total_earned_coins + ?1,
                    total_earned_tickets = total_earned_tickets + ?2,
                    last_active = ?3
                WHERE id = ?4
                "#,
                params![reward_coins.max(0), reward_tickets.max(0), now, passport_id],
            )?;
        }

        let _ = self.evaluate_and_unlock_achievements(passport_id);
        let updated = self.get_passport(passport_id)?.expect("passport exists");
        Ok(Ok(updated))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_passport_lifecycle() {
        let db = Database::new_in_memory().unwrap();
        let p = db.create_guest_passport("Pancho", "🤼").unwrap();
        assert_eq!(p.nickname, "Pancho");
        assert_eq!(p.coins, 50);
        assert_eq!(p.tickets, 5);

        // Award
        let updated = db
            .award_rewards(&p.id, "rayuela", 15, 2, 95, Some("Tiro de oro"))
            .unwrap()
            .unwrap();
        assert_eq!(updated.coins, 65);
        assert_eq!(updated.tickets, 7);
        assert_eq!(updated.games_played, 1);

        // Unknown passport should return None
        assert!(db
            .award_rewards("nonexistent-id", "rayuela", 10, 1, 10, None)
            .unwrap()
            .is_none());

        // Set PIN and login
        db.set_pin(&p.id, "1234").unwrap();
        let logged = db.login_with_pin("pancho", "1234").unwrap().unwrap();
        assert_eq!(logged.id, p.id);

        // Leaderboard
        let lb = db.get_global_leaderboard(5).unwrap();
        assert_eq!(lb.len(), 1);
        assert_eq!(lb[0].nickname, "Pancho");

        let glb = db.get_game_leaderboard("rayuela", 5).unwrap();
        assert_eq!(glb.len(), 1);
        assert_eq!(glb[0].high_score, 95);
    }

    #[test]
    fn test_launch_tokens_and_scope() {
        let db = Database::new_in_memory().unwrap();
        let p = db.create_guest_passport("Lupita", "🌺").unwrap();

        let (token, exp) = db
            .create_launch_token(&p.id, "loteria", Some("FAM123"), 300)
            .unwrap()
            .unwrap();
        assert!(token.starts_with("flt_"));
        assert!(exp > current_timestamp());

        // Valid game matches
        let verified = db.verify_launch_token(&token, "loteria").unwrap();
        assert_eq!(verified, Some((p.id.clone(), Some("FAM123".to_string()))));

        // Wrong game fails
        assert!(db
            .verify_launch_token(&token, "pirinola")
            .unwrap()
            .is_none());
        // Unknown passport cannot mint token
        assert!(db
            .create_launch_token("missing", "loteria", None, 300)
            .unwrap()
            .is_none());
    }

    #[test]
    fn test_mesa_and_progress_lifecycle() {
        let db = Database::new_in_memory().unwrap();
        let host = db.create_guest_passport("Abuela", "👑").unwrap();
        let guest = db.create_guest_passport("Tio", "🤠").unwrap();

        let mesa = db
            .create_mesa("Posada Familia", &host.id, &host.nickname, &host.avatar)
            .unwrap();
        assert_eq!(mesa.code.len(), 6);
        assert_eq!(mesa.members.len(), 1);

        let joined = db
            .join_mesa(&mesa.code, &guest.id, &guest.nickname, &guest.avatar)
            .unwrap()
            .unwrap();
        assert_eq!(joined.members.len(), 2);

        let voted = db
            .vote_mesa_game(&mesa.code, &guest.id, "pirinola")
            .unwrap()
            .unwrap();
        assert_eq!(voted.votes.get("pirinola"), Some(&1));

        let fav = db
            .toggle_mesa_favorite(&mesa.code, "loteria")
            .unwrap()
            .unwrap();
        assert_eq!(fav.favorite_games, vec!["loteria".to_string()]);

        let launched = db
            .launch_mesa_game(&mesa.code, "pirinola", Some("ROOM9"), None)
            .unwrap()
            .unwrap();
        assert_eq!(launched.active_game_id.as_deref(), Some("pirinola"));
        assert!(launched.votes.is_empty());

        db.add_mesa_points(&mesa.code, &guest.id, 40, 1).unwrap();
        let after = db.get_mesa(&mesa.code).unwrap().unwrap();
        assert_eq!(after.members[0].passport_id, guest.id);
        assert_eq!(after.members[0].points, 40);

        let progress = db.get_passport_progress(&host.id).unwrap();
        assert!(progress
            .achievements
            .iter()
            .any(|a| a.achievement_id == "family_night"));

        let claimed = db
            .claim_challenge(&host.id, "daily_play", &progress.day_key, 25, 3)
            .unwrap()
            .unwrap();
        assert_eq!(claimed.coins, 75);
        assert_eq!(claimed.tickets, 8);

        // Duplicate claim rejected
        let dup = db
            .claim_challenge(&host.id, "daily_play", &progress.day_key, 25, 3)
            .unwrap();
        assert!(dup.is_err());
    }
}
