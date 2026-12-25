//! Cryptographic identity, fail-closed ACL evaluation, and pinned invite
//! verification for RiddleNote sync.

use std::fs;
use std::path::Path;

use crate::error::{SyncError, SyncResult};
use crate::fs_atomic::write_bytes_atomic;
use crate::paths::clean_rel;

/// Generate 32 cryptographically strong random bytes using the OS CSPRNG.
/// Replaces the predictable `blake3(secs || pid || subsec_nanos)` seed in v1.
pub fn generate_secret_key_bytes() -> SyncResult<[u8; 32]> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| SyncError::Crypto(format!("OS CSPRNG failed: {e}")))?;
    Ok(key)
}

/// Load a 32-byte identity key from `key_path`, or generate and atomically
/// persist a new CSPRNG key (with `0o600` permissions on Unix).
pub fn load_or_create_secret_key_bytes(key_path: &Path) -> SyncResult<[u8; 32]> {
    if key_path.exists() {
        let bytes = fs::read(key_path)?;
        if bytes.len() == 32 {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            return Ok(arr);
        }
        return Err(SyncError::CorruptData(format!(
            "secret key at {} has invalid length {} (expected 32)",
            key_path.display(),
            bytes.len()
        )));
    }
    let key = generate_secret_key_bytes()?;
    write_bytes_atomic(key_path, &key)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(key_path, fs::Permissions::from_mode(0o600));
    }
    Ok(key)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerAcl {
    pub node_id: String,
    pub role: String,
    pub allowed_paths: Vec<String>,
}

/// Fail-closed authorization check for reading or writing `share_rel`.
/// Returns `false` if the peer is unknown, the role is unrecognized, or the
/// path falls outside `allowed_paths`.
pub fn is_peer_authorized_fail_closed(
    owner_node_id: &str,
    peers: &[PeerAcl],
    actor_node_id: &str,
    share_rel: &str,
    require_write: bool,
) -> bool {
    if actor_node_id.is_empty() {
        return false;
    }
    if !owner_node_id.is_empty() && actor_node_id == owner_node_id {
        return true;
    }
    let Some(peer) = peers.iter().find(|p| p.node_id == actor_node_id) else {
        return false;
    };
    let can_write = matches!(peer.role.as_str(), "editor" | "admin" | "owner");
    let can_read = can_write || peer.role == "viewer";
    if require_write && !can_write {
        return false;
    }
    if !can_read {
        return false;
    }
    if peer.allowed_paths.is_empty() {
        return true;
    }
    let norm = clean_rel(share_rel);
    if norm.is_empty() {
        return false;
    }
    peer.allowed_paths.iter().any(|allowed| {
        let a = clean_rel(allowed);
        !a.is_empty() && (norm == a || norm.starts_with(&format!("{a}/")))
    })
}

/// Verify an incoming `JoinNotify` strictly against a locally recorded pending
/// `OutgoingJoin` — never trusting `owner_node_id` or `peers` from the payload.
pub fn verify_join_notify_sender(
    remote_peer_id: &str,
    effective_sender_id: &str,
    pending_join_inviter_id: Option<&str>,
    pending_join_owner_id: Option<&str>,
) -> SyncResult<()> {
    if remote_peer_id.is_empty() || effective_sender_id != remote_peer_id {
        return Err(SyncError::Unauthorized(
            "mismatched JoinNotify sender identity".to_string(),
        ));
    }
    let matches_inviter = pending_join_inviter_id
        .filter(|s| !s.is_empty())
        .is_some_and(|inv| inv == remote_peer_id);
    let matches_owner = pending_join_owner_id
        .filter(|s| !s.is_empty())
        .is_some_and(|own| own == remote_peer_id);
    if matches_inviter || matches_owner {
        Ok(())
    } else {
        Err(SyncError::Unauthorized(
            "JoinNotify rejected: sender does not match a local pending invite".to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_keys_differ_and_persist() {
        let k1 = generate_secret_key_bytes().unwrap();
        let k2 = generate_secret_key_bytes().unwrap();
        assert_ne!(k1, k2);
        let dir = std::env::temp_dir().join(format!("rn-auth-test-{}", uuid::Uuid::now_v7()));
        let key_path = dir.join("iroh_secret.key");
        let created = load_or_create_secret_key_bytes(&key_path).unwrap();
        let loaded = load_or_create_secret_key_bytes(&key_path).unwrap();
        assert_eq!(created, loaded);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn join_notify_rejects_unpinned_spoofed_owner() {
        assert!(verify_join_notify_sender("evil", "evil", None, None).is_err());
        assert!(verify_join_notify_sender("evil", "evil", Some("alice"), Some("owner")).is_err());
        assert!(verify_join_notify_sender("alice", "bob", Some("alice"), Some("owner")).is_err());
        assert!(verify_join_notify_sender("alice", "alice", Some("alice"), Some("owner")).is_ok());
        assert!(verify_join_notify_sender("owner", "owner", Some("alice"), Some("owner")).is_ok());
    }

    #[test]
    fn acl_fails_closed_for_unknown_peers_and_viewers() {
        let peers = vec![PeerAcl {
            node_id: "viewer-1".to_string(),
            role: "viewer".to_string(),
            allowed_paths: vec!["Docs".to_string()],
        }];
        assert!(!is_peer_authorized_fail_closed("owner", &peers, "stranger", "Docs/a.md", false));
        assert!(is_peer_authorized_fail_closed("owner", &peers, "viewer-1", "Docs/a.md", false));
        assert!(!is_peer_authorized_fail_closed("owner", &peers, "viewer-1", "Docs/a.md", true));
        assert!(!is_peer_authorized_fail_closed("owner", &peers, "viewer-1", "Private/a.md", false));
        assert!(is_peer_authorized_fail_closed("owner", &peers, "owner", "Private/a.md", true));
    }
}
