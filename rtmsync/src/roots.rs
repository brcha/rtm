//! The certificate roots a phone trusts, read from its files and handed to libgit2 from memory:
//! the OpenSSL built into the program cannot read them itself.

use std::path::Path;

const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

/// The PEM certificate blocks in the files of the first directory of `dirs` that holds any.
/// Android's files carry text after the block; unreadable files, files without a block and
/// directories that cannot be read are skipped.
pub(crate) fn pem_blocks(dirs: &[&Path]) -> Vec<String> {
    dirs.iter()
        .map(|dir| blocks_in(dir))
        .find(|blocks| !blocks.is_empty())
        .unwrap_or_default()
}

fn blocks_in(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut blocks = Vec::new();
    for entry in entries.flatten() {
        let Ok(bytes) = std::fs::read(entry.path()) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let mut rest = text.as_ref();
        while let Some(start) = rest.find(BEGIN) {
            let Some(length) = rest[start..].find(END) else {
                break;
            };
            let end = start + length + END.len();
            blocks.push(format!("{}\n", &rest[start..end]));
            rest = &rest[end..];
        }
    }
    blocks
}

/// Adds the phone's certificate roots to libgit2's store. Returns how many were added; none when
/// the directories hold no usable certificate, in which case an HTTPS remote fails with libgit2's
/// own certificate error, as verification is never switched off.
///
/// # Safety
/// libgit2 must be initialised, and no other thread may be inside libgit2.
#[cfg(target_os = "android")]
pub(crate) unsafe fn add_android_roots() -> usize {
    // `/apex` holds the roots from Android 14 on, `/system` on every version.
    let dirs = [
        Path::new("/apex/com.android.conscrypt/cacerts"),
        Path::new("/system/etc/security/cacerts"),
    ];
    pem_blocks(&dirs)
        .iter()
        // SAFETY: the caller guarantees what `add_to_libgit2` needs.
        .filter(|block| unsafe { add_to_libgit2(block.as_bytes()) })
        .count()
}

/// Parses one PEM block with OpenSSL from memory and gives it to libgit2, which keeps its own
/// reference to the certificate. A block that does not parse is skipped.
///
/// # Safety
/// libgit2 must be initialised, and no other thread may be inside libgit2.
#[cfg(target_os = "android")]
unsafe fn add_to_libgit2(pem: &[u8]) -> bool {
    use std::ffi::{c_int, c_void};
    use std::ptr::null_mut;

    let Ok(length) = c_int::try_from(pem.len()) else {
        return false;
    };
    // SAFETY: `pem` is valid for `length` bytes and outlives `bio`, which only reads it.
    let bio = unsafe { openssl_sys::BIO_new_mem_buf(pem.as_ptr().cast::<c_void>(), length) };
    if bio.is_null() {
        return false;
    }
    // SAFETY: `bio` is a live memory BIO; a null output slot, callback and user data are allowed.
    let certificate = unsafe { openssl_sys::PEM_read_bio_X509(bio, null_mut(), None, null_mut()) };
    // SAFETY: `bio` came from `BIO_new_mem_buf` above and is not used again.
    unsafe { openssl_sys::BIO_free_all(bio) };
    if certificate.is_null() {
        return false;
    }
    // SAFETY: `certificate` is a live X509 and the option takes one pointer; libgit2 adds it to its
    // store, which takes its own reference.
    let added = unsafe {
        libgit2_sys::git_libgit2_opts(
            libgit2_sys::GIT_OPT_ADD_SSL_X509_CERT as c_int,
            certificate.cast::<c_void>(),
        )
    } == 0;
    // SAFETY: this frees our reference to `certificate`, which is not used again.
    unsafe { openssl_sys::X509_free(certificate) };
    added
}

#[cfg(test)]
#[path = "tests/roots_listing_tests.rs"]
mod listing_tests;
