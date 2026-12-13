//! The translator's text as the shader cache key of a host that is not NVIDIA's takes it
//! (`hle_shader::host_text`): the NVIDIA-only blocks left out, the rest held to a digest.
//!
//! A change that only an NVIDIA host runs goes inside the markers and leaves the digest as it
//! is, so every other card keeps its translations. A change that the other hosts run too moves
//! it: put the new value here with that change, knowing that every player then translates (and
//! their driver compiles) every shader again at the next start.

use hle_shader::host_text;

/// The text the key takes on a host that is not NVIDIA's: as released in v2026.12.13.0224.
const OTHER_HOSTS: &str = "f400dd18b4432de7c86524916dfe80b7344996698d64ad8b40bafccb5dea14b1";

fn key_sources() -> Vec<&'static str> {
    let mut all = hle_shader::sources().to_vec();
    // (the cache's own source is in its key too)
    all.push(include_str!("../../hle-gpu/src/shader_cache.rs"));
    all
}

#[test]
fn the_markers_pair_up() {
    for source in key_sources() {
        assert!(
            host_text::without_nvidia(source).is_some(),
            "NVIDIA-ONLY markers that do not pair up in the file that begins {:?}",
            source.lines().next()
        );
    }
}

#[test]
fn other_hosts_keep_their_key() {
    let mut hash = blake3::Hasher::new();
    for source in key_sources() {
        let text = host_text::for_host(source, false).replace("\r\n", "\n");
        hash.update(&(text.len() as u64).to_le_bytes());
        hash.update(text.as_bytes());
    }
    assert_eq!(hash.finalize().to_hex().as_str(), OTHER_HOSTS, "see this file's head");
}
