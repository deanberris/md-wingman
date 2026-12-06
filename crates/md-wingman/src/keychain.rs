//! md-wingman's own keychain: a keychain file in the app's data directory
//! (on macOS, `~/Library/Application Support/md-wingman/keychain/`) that
//! holds the TypeSafe key and the model providers' keys and tokens. The app never
//! keeps anything in the login keychain.
//!
//! The file is an ordinary macOS keychain, encrypted with a random password
//! the app made up and keeps beside it in a file only the user can read.
//! The app unlocks it itself for each read or write and locks it again
//! after, so macOS never asks for anything: no prompt at launch, after a
//! rebuild or after an update, whatever the build is signed with. The keychain isn't on the user's search list, so other apps
//! and Keychain Access don't see it unless pointed at the file.
//!
//! Earlier versions kept both secrets in the login keychain. The first time
//! one is wanted, it is moved here and removed from the login keychain.

// Off macOS only the stub at the bottom is built, which uses half of this.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// The TypeSafe API key for the Jev pre-filter.
pub const TYPESAFE_KEY: &str = "typesafe-api-key";
/// The token for an Anthropic-compatible model provider, such as OpenRouter.
pub const PROVIDER_TOKEN: &str = "model-provider-token";
/// The API keys for the providers that have their own entry in the Model
/// Provider panel, one each, so switching between them loses none.
pub const ANTHROPIC_KEY: &str = "anthropic-api-key";
pub const OPENAI_KEY: &str = "openai-api-key";
pub const GEMINI_KEY: &str = "gemini-api-key";

/// The service name on every item, here and in the login keychain before.
const SERVICE: &str = "md-wingman";
const KEYCHAIN_FILE: &str = "md-wingman.keychain-db";
const PASSWORD_FILE: &str = "keychain-password";

/// One keychain operation at a time: turning Keychain prompts off is a
/// switch for the whole process.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The secret kept under `account`, if there is one. Blocks, and the first
/// time may bring up macOS's prompt for the login keychain (to move an
/// older version's secret over), so call it off the main thread, at launch
/// or when the person asks for something.
pub fn load(account: &str) -> Result<Option<String>, String> {
    Vault::for_app()?.load(account, &LoginKeychain)
}

pub fn store(account: &str, secret: &str) -> Result<(), String> {
    Vault::for_app()?.store(account, secret, &LoginKeychain)
}

pub fn clear(account: &str) -> Result<(), String> {
    Vault::for_app()?.clear(account, &LoginKeychain)
}

/// Where older versions kept the secrets: the login keychain for real, a
/// fake in tests.
pub trait Legacy {
    fn load(&self, account: &str) -> Result<Option<String>, String>;
    fn clear(&self, account: &str) -> Result<(), String>;
}

/// The login keychain, read only to move secrets out of it.
pub struct LoginKeychain;

impl LoginKeychain {
    fn entry(account: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, account).map_err(|e| e.to_string())
    }
}

impl Legacy for LoginKeychain {
    fn load(&self, account: &str) -> Result<Option<String>, String> {
        match Self::entry(account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn clear(&self, account: &str) -> Result<(), String> {
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// The app's keychain file, its password file and the notes on what has
/// been moved out of the login keychain, all in one directory.
pub struct Vault {
    dir: PathBuf,
}

impl Vault {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn for_app() -> Result<Self, String> {
        if let Some(dir) = std::env::var_os("WINGMAN_DATA_DIR") {
            return Ok(Self::new(PathBuf::from(dir).join("keychain")));
        }
        let data = dirs::data_dir().ok_or("there is no data directory to keep the keychain in")?;
        Ok(Self::new(data.join("md-wingman").join("keychain")))
    }

    pub fn keychain_path(&self) -> PathBuf {
        self.dir.join(KEYCHAIN_FILE)
    }

    fn password_path(&self) -> PathBuf {
        self.dir.join(PASSWORD_FILE)
    }

    /// Whether `account` has already been looked for in the login keychain.
    fn moved_marker(&self, account: &str) -> PathBuf {
        self.dir.join(format!("moved-{account}"))
    }

    pub fn load(&self, account: &str, legacy: &dyn Legacy) -> Result<Option<String>, String> {
        let _lock = lock();
        if let Some(secret) = native::read(self, account)? {
            return Ok(Some(secret));
        }
        if self.moved_marker(account).exists() {
            return Ok(None);
        }
        let Some(secret) = legacy.load(account)? else {
            self.mark_moved(account);
            return Ok(None);
        };
        native::write(self, account, &secret)?;
        log::info!(target: "keychain", "moved {account} from the login keychain to md-wingman's own");
        self.leave_login_keychain(account, legacy);
        Ok(Some(secret))
    }

    pub fn store(&self, account: &str, secret: &str, legacy: &dyn Legacy) -> Result<(), String> {
        let _lock = lock();
        native::write(self, account, secret)?;
        self.leave_login_keychain(account, legacy);
        Ok(())
    }

    pub fn clear(&self, account: &str, legacy: &dyn Legacy) -> Result<(), String> {
        let _lock = lock();
        native::delete(self, account)?;
        self.leave_login_keychain(account, legacy);
        Ok(())
    }

    /// Removes an older version's copy from the login keychain, once. If it
    /// can't be removed it is left there, and never read again.
    fn leave_login_keychain(&self, account: &str, legacy: &dyn Legacy) {
        if self.moved_marker(account).exists() {
            return;
        }
        if let Err(e) = legacy.clear(account) {
            log::warn!(target: "keychain", "couldn't remove {account} from the login keychain: {e}");
        }
        self.mark_moved(account);
    }

    fn mark_moved(&self, account: &str) {
        let result = self.make_dir().and_then(|()| {
            std::fs::write(self.moved_marker(account), b"").map_err(|e| e.to_string())
        });
        if let Err(e) = result {
            log::warn!(target: "keychain", "couldn't note that {account} has been moved: {e}");
        }
    }

    /// The directory, for the user's eyes only.
    fn make_dir(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        restrict(&self.dir, 0o700)
    }

    fn read_password(&self) -> Option<String> {
        let password = std::fs::read_to_string(self.password_path()).ok()?;
        let password = password.trim();
        (!password.is_empty()).then(|| password.to_owned())
    }

    /// Makes up a new password and saves it where only the user can read it.
    fn new_password(&self) -> Result<String, String> {
        let mut bytes = [0u8; 32];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut random| random.read_exact(&mut bytes))
            .map_err(|e| format!("couldn't make a password for the keychain: {e}"))?;
        let password: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();

        self.make_dir()?;
        let path = self.password_path();
        // Start afresh, so the file is created with the right permissions.
        let _ = std::fs::remove_file(&path);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(&path)
            .and_then(|mut file| file.write_all(password.as_bytes()))
            .map_err(|e| format!("couldn't save the keychain's password: {e}"))?;
        Ok(password)
    }
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn restrict(_path: &Path, _mode: u32) -> Result<(), String> {
    Ok(())
}

/// The keychain itself only exists on macOS, the only place the app runs.
/// Elsewhere (the Linux build that runs the headless tests) there is none.
#[cfg(not(target_os = "macos"))]
mod native {
    use super::Vault;

    const UNSUPPORTED: &str = "md-wingman's keychain needs macOS";

    pub fn read(_vault: &Vault, _account: &str) -> Result<Option<String>, String> {
        Err(UNSUPPORTED.into())
    }

    pub fn write(_vault: &Vault, _account: &str, _secret: &str) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }

    pub fn delete(_vault: &Vault, _account: &str) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
}

#[cfg(target_os = "macos")]
mod native {
    use std::os::raw::{c_char, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr;

    use core_foundation::array::{CFArray, CFArrayRef};
    use core_foundation::base::{CFType, CFTypeRef, OSStatus, TCFType};
    use core_foundation::string::{CFString, CFStringRef};
    use security_framework::base::Error;
    use security_framework::os::macos::access::SecAccess;
    use security_framework::os::macos::keychain::{
        CreateOptions, KeychainUserInteractionLock, SecKeychain, SecPreferencesDomain,
    };
    use security_framework_sys::base::{
        SecAccessRef, SecKeychainAttribute, SecKeychainAttributeList, SecKeychainItemRef,
        SecKeychainRef, errSecAuthFailed, errSecItemNotFound,
    };

    use super::{SERVICE, Vault};

    /// `kSecGenericPasswordItemClass`, `kSecServiceItemAttr` and
    /// `kSecAccountItemAttr`: four-character codes from SecKeychainItem.h.
    const GENERIC_PASSWORD: u32 = u32::from_be_bytes(*b"genp");
    const SERVICE_ATTR: u32 = u32::from_be_bytes(*b"svce");
    const ACCOUNT_ATTR: u32 = u32::from_be_bytes(*b"acct");

    // The parts of Keychain Services that security-framework doesn't wrap.
    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecACLAuthorizationDecrypt: CFStringRef;

        fn SecAccessCreate(
            descriptor: CFStringRef,
            trusted_list: CFArrayRef,
            access: *mut SecAccessRef,
        ) -> OSStatus;
        fn SecAccessCopyMatchingACLList(
            access: SecAccessRef,
            authorization_tag: CFTypeRef,
        ) -> CFArrayRef;
        fn SecACLSetContents(
            acl: CFTypeRef,
            application_list: CFArrayRef,
            description: CFStringRef,
            prompt_selector: u16,
        ) -> OSStatus;
        fn SecKeychainItemCreateFromContent(
            item_class: u32,
            attributes: *mut SecKeychainAttributeList,
            length: u32,
            data: *const c_void,
            keychain: SecKeychainRef,
            initial_access: SecAccessRef,
            item: *mut SecKeychainItemRef,
        ) -> OSStatus;
        fn SecKeychainCopyDomainSearchList(
            domain: SecPreferencesDomain,
            search_list: *mut CFArrayRef,
        ) -> OSStatus;
        fn SecKeychainSetDomainSearchList(
            domain: SecPreferencesDomain,
            search_list: CFArrayRef,
        ) -> OSStatus;
        fn SecKeychainLock(keychain: SecKeychainRef) -> OSStatus;
        fn SecKeychainDelete(keychain: SecKeychainRef) -> OSStatus;
        fn SecKeychainGetPath(
            keychain: SecKeychainRef,
            path_length: *mut u32,
            path: *mut c_char,
        ) -> OSStatus;
    }

    fn describe(error: Error) -> String {
        format!("{error} ({})", error.code())
    }

    fn check(status: OSStatus) -> Result<(), String> {
        if status == 0 {
            return Ok(());
        }
        Err(describe(Error::from_code(status)))
    }

    /// No Keychain prompts while this lives: anything that would ask the
    /// person something fails instead.
    fn quietly() -> Result<KeychainUserInteractionLock, String> {
        SecKeychain::disable_user_interaction().map_err(describe)
    }

    /// The keychain, unlocked for as long as this lives and locked again
    /// after, so its items are only within reach while the app reads or
    /// writes one.
    struct Unlocked(SecKeychain);

    impl std::ops::Deref for Unlocked {
        type Target = SecKeychain;

        fn deref(&self) -> &SecKeychain {
            &self.0
        }
    }

    impl Drop for Unlocked {
        fn drop(&mut self) {
            // SAFETY: the keychain is live.
            let status = unsafe { SecKeychainLock(self.0.as_concrete_TypeRef()) };
            if let Err(e) = check(status) {
                log::warn!(target: "keychain", "couldn't lock the keychain again: {e}");
            }
        }
    }

    enum Opened {
        Ready(Unlocked),
        /// There is no keychain file yet.
        Missing,
        /// The file is there, but its password is lost or wrong.
        Unusable,
    }

    fn open(vault: &Vault) -> Result<Opened, String> {
        let path = vault.keychain_path();
        if !path.exists() {
            return Ok(Opened::Missing);
        }
        let Some(password) = vault.read_password() else {
            return Ok(Opened::Unusable);
        };
        let mut keychain = SecKeychain::open(&path).map_err(describe)?;
        match keychain.unlock(Some(&password)) {
            Ok(()) => Ok(Opened::Ready(Unlocked(keychain))),
            Err(e) if e.code() == errSecAuthFailed => Ok(Opened::Unusable),
            Err(e) => Err(describe(e)),
        }
    }

    fn create(vault: &Vault) -> Result<Unlocked, String> {
        let password = vault.new_password()?;
        let path = vault.keychain_path();
        let keychain = CreateOptions::new()
            .password(&password)
            .create(&path)
            .map(Unlocked)
            .map_err(|e| format!("couldn't create md-wingman's keychain: {}", describe(e)))?;
        if let Err(e) = leave_search_list(&path) {
            log::warn!(target: "keychain", "couldn't take the keychain off the search list: {e}");
        }
        log::info!(target: "keychain", "created md-wingman's keychain");
        Ok(keychain)
    }

    /// The keychain to write to, made if it isn't there. One whose password
    /// is lost can't be read by anyone, so it is replaced.
    fn open_or_create(vault: &Vault) -> Result<Unlocked, String> {
        match open(vault)? {
            Opened::Ready(keychain) => return Ok(keychain),
            Opened::Missing => {}
            Opened::Unusable => {
                log::warn!(target: "keychain", "the keychain can't be unlocked: starting a new one");
                discard(&vault.keychain_path())?;
            }
        }
        create(vault)
    }

    /// Deletes the keychain file through Keychain Services, which also
    /// forgets it: a file removed behind its back still "exists" for the
    /// rest of the process, and can't be created again.
    fn discard(path: &Path) -> Result<(), String> {
        let keychain = SecKeychain::open(path).map_err(describe)?;
        // SAFETY: the keychain is live.
        check(unsafe { SecKeychainDelete(keychain.as_concrete_TypeRef()) })?;
        if path.exists() {
            std::fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn read(vault: &Vault, account: &str) -> Result<Option<String>, String> {
        let _quiet = quietly()?;
        let Opened::Ready(keychain) = open(vault)? else {
            return Ok(None);
        };
        match keychain.find_generic_password(SERVICE, account) {
            Ok((secret, _item)) => String::from_utf8(secret.to_vec())
                .map(Some)
                .map_err(|_| "the saved secret isn't text".to_owned()),
            Err(e) if e.code() == errSecItemNotFound => Ok(None),
            Err(e) => Err(describe(e)),
        }
    }

    pub fn write(vault: &Vault, account: &str, secret: &str) -> Result<(), String> {
        let _quiet = quietly()?;
        let keychain = open_or_create(vault)?;
        // Replace rather than update, so the item always has the access
        // set below.
        if let Ok((_, item)) = keychain.find_generic_password(SERVICE, account) {
            item.delete();
        }
        add(&keychain, account, secret)
    }

    pub fn delete(vault: &Vault, account: &str) -> Result<(), String> {
        let _quiet = quietly()?;
        let Opened::Ready(keychain) = open(vault)? else {
            return Ok(());
        };
        match keychain.find_generic_password(SERVICE, account) {
            Ok((_, item)) => {
                item.delete();
                Ok(())
            }
            Err(e) if e.code() == errSecItemNotFound => Ok(()),
            Err(e) => Err(describe(e)),
        }
    }

    /// An access object that lets any application read the item without a
    /// prompt. macOS ties an item's default access to the code signature of
    /// the app that made it, and an ad-hoc signature changes with every
    /// build, so the default would lock each new build out of the last
    /// one's items. What guards these items is the keychain's password.
    fn open_access() -> Result<SecAccess, String> {
        let description = CFString::from_static_string(SERVICE);
        let mut access: SecAccessRef = ptr::null_mut();
        // SAFETY: `description` is a live CFString, a null list of trusted
        // applications is allowed, and `access` is a valid out-pointer.
        check(unsafe {
            SecAccessCreate(description.as_concrete_TypeRef(), ptr::null(), &mut access)
        })?;
        // SAFETY: on success SecAccessCreate hands back an access object
        // that we own.
        let access = unsafe { SecAccess::wrap_under_create_rule(access) };

        // SAFETY: `access` is live, and the tag is a constant CFString from
        // the Security framework.
        let acls = unsafe {
            SecAccessCopyMatchingACLList(
                access.as_concrete_TypeRef(),
                kSecACLAuthorizationDecrypt.cast(),
            )
        };
        if acls.is_null() {
            return Err("the keychain item's access list is empty".into());
        }
        // SAFETY: a non-null result is an array we own.
        let acls: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(acls) };
        for acl in &acls {
            // SAFETY: `acl` is a live SecACL from the array; a null
            // application list means any application.
            check(unsafe {
                SecACLSetContents(
                    acl.as_CFTypeRef(),
                    ptr::null(),
                    description.as_concrete_TypeRef(),
                    0,
                )
            })?;
        }
        Ok(access)
    }

    fn add(keychain: &SecKeychain, account: &str, secret: &str) -> Result<(), String> {
        let access = open_access()?;
        let mut attributes = [
            SecKeychainAttribute {
                tag: SERVICE_ATTR,
                length: SERVICE.len() as u32,
                data: SERVICE.as_ptr() as *mut c_void,
            },
            SecKeychainAttribute {
                tag: ACCOUNT_ATTR,
                length: account.len() as u32,
                data: account.as_ptr() as *mut c_void,
            },
        ];
        let mut list = SecKeychainAttributeList {
            count: attributes.len() as u32,
            attr: attributes.as_mut_ptr(),
        };
        // SAFETY: the attribute list and the secret outlive the call, which
        // copies them and doesn't write through the data pointers; the
        // keychain and the access object are live; no item is asked for.
        check(unsafe {
            SecKeychainItemCreateFromContent(
                GENERIC_PASSWORD,
                &mut list,
                secret.len() as u32,
                secret.as_ptr().cast(),
                keychain.as_concrete_TypeRef(),
                access.as_concrete_TypeRef(),
                ptr::null_mut(),
            )
        })
    }

    /// Creating a keychain puts it on the user's search list, where
    /// Keychain Access and other apps' searches would find it. Take it off:
    /// the app opens it by path.
    fn leave_search_list(path: &Path) -> Result<(), String> {
        let mut list: CFArrayRef = ptr::null();
        // SAFETY: `list` is a valid out-pointer.
        check(unsafe { SecKeychainCopyDomainSearchList(SecPreferencesDomain::User, &mut list) })?;
        if list.is_null() {
            return Ok(());
        }
        // SAFETY: on success the list is an array of keychains we own.
        let list: CFArray<SecKeychain> = unsafe { CFArray::wrap_under_create_rule(list) };
        let ours = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let others: Vec<SecKeychain> = list
            .iter()
            .filter(|keychain| path_of(keychain).is_none_or(|p| p != ours))
            .map(|keychain| keychain.clone())
            .collect();
        if others.len() == list.len() as usize || others.is_empty() {
            return Ok(());
        }
        let others = CFArray::from_CFTypes(&others);
        // SAFETY: `others` is a live array of keychains.
        check(unsafe {
            SecKeychainSetDomainSearchList(SecPreferencesDomain::User, others.as_concrete_TypeRef())
        })
    }

    fn path_of(keychain: &SecKeychain) -> Option<std::path::PathBuf> {
        let mut buffer = [0u8; 4096];
        let mut length = buffer.len() as u32;
        // SAFETY: `buffer` is `length` bytes long, and the call writes at
        // most that many and sets `length` to what it wrote.
        let status = unsafe {
            SecKeychainGetPath(
                keychain.as_concrete_TypeRef(),
                &mut length,
                buffer.as_mut_ptr().cast(),
            )
        };
        if status != 0 {
            return None;
        }
        let path = Path::new(std::ffi::OsStr::from_bytes(buffer.get(..length as usize)?));
        Some(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    /// A login keychain that never was: what it holds, and what was asked.
    #[derive(Default)]
    struct FakeLegacy {
        secrets: RefCell<HashMap<String, String>>,
        reads: RefCell<u32>,
        fail_clear: bool,
    }

    impl FakeLegacy {
        fn holding(account: &str, secret: &str) -> Self {
            let legacy = Self::default();
            legacy
                .secrets
                .borrow_mut()
                .insert(account.to_owned(), secret.to_owned());
            legacy
        }
    }

    impl Legacy for FakeLegacy {
        fn load(&self, account: &str) -> Result<Option<String>, String> {
            *self.reads.borrow_mut() += 1;
            Ok(self.secrets.borrow().get(account).cloned())
        }

        fn clear(&self, account: &str) -> Result<(), String> {
            if self.fail_clear {
                return Err("denied".into());
            }
            self.secrets.borrow_mut().remove(account);
            Ok(())
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn there_is_no_keychain_off_macos() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path());
        assert!(vault.load(TYPESAFE_KEY, &FakeLegacy::default()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn the_password_file_is_for_the_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("keychain"));
        let password = vault.new_password().unwrap();
        assert_eq!(password.len(), 64);
        assert_eq!(vault.read_password().as_deref(), Some(password.as_str()));
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&vault.password_path()), 0o600);
        assert_eq!(mode(&vault.dir), 0o700);
        // A second password replaces the first.
        assert_ne!(vault.new_password().unwrap(), password);
    }

    #[cfg(target_os = "macos")]
    mod macos {
        use super::*;

        fn vault() -> (tempfile::TempDir, Vault) {
            let dir = tempfile::tempdir().unwrap();
            let vault = Vault::new(dir.path().join("keychain"));
            (dir, vault)
        }

        #[test]
        fn stores_loads_and_clears() {
            let (_dir, vault) = vault();
            let legacy = FakeLegacy::default();
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(None));
            assert!(!vault.keychain_path().exists(), "reading doesn't create it");

            vault.store(TYPESAFE_KEY, "first", &legacy).unwrap();
            vault.store(PROVIDER_TOKEN, "token", &legacy).unwrap();
            vault.store(TYPESAFE_KEY, "second", &legacy).unwrap();
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(Some("second".into())));
            assert_eq!(
                vault.load(PROVIDER_TOKEN, &legacy),
                Ok(Some("token".into()))
            );

            vault.clear(TYPESAFE_KEY, &legacy).unwrap();
            vault.clear(TYPESAFE_KEY, &legacy).unwrap();
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(None));
            assert_eq!(
                vault.load(PROVIDER_TOKEN, &legacy),
                Ok(Some("token".into()))
            );
        }

        #[test]
        fn moves_a_secret_out_of_the_login_keychain_once() {
            let (_dir, vault) = vault();
            let legacy = FakeLegacy::holding(TYPESAFE_KEY, "old");
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(Some("old".into())));
            assert!(
                legacy.secrets.borrow().is_empty(),
                "removed from the login keychain"
            );

            // From here on the login keychain is never read again, even
            // once the key is cleared.
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(Some("old".into())));
            vault.clear(TYPESAFE_KEY, &legacy).unwrap();
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(None));
            assert_eq!(*legacy.reads.borrow(), 1);
        }

        #[test]
        fn looks_in_the_login_keychain_only_once_when_it_is_empty() {
            let (_dir, vault) = vault();
            let legacy = FakeLegacy::default();
            assert_eq!(vault.load(PROVIDER_TOKEN, &legacy), Ok(None));
            assert_eq!(vault.load(PROVIDER_TOKEN, &legacy), Ok(None));
            assert_eq!(*legacy.reads.borrow(), 1);
        }

        #[test]
        fn a_copy_that_cant_be_removed_is_never_read_again() {
            let (_dir, vault) = vault();
            let legacy = FakeLegacy {
                fail_clear: true,
                ..FakeLegacy::holding(TYPESAFE_KEY, "old")
            };
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(Some("old".into())));
            vault.clear(TYPESAFE_KEY, &legacy).unwrap();
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(None));
            assert_eq!(*legacy.reads.borrow(), 1);
        }

        #[test]
        fn saving_a_new_secret_drops_the_old_copy() {
            let (_dir, vault) = vault();
            let legacy = FakeLegacy::holding(TYPESAFE_KEY, "old");
            vault.store(TYPESAFE_KEY, "new", &legacy).unwrap();
            assert!(legacy.secrets.borrow().is_empty());
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(Some("new".into())));
            assert_eq!(*legacy.reads.borrow(), 0);
        }

        #[test]
        fn a_lost_password_reads_as_empty_and_a_save_starts_again() {
            let (_dir, vault) = vault();
            let legacy = FakeLegacy::default();
            vault.store(TYPESAFE_KEY, "first", &legacy).unwrap();

            std::fs::write(vault.password_path(), "not the password").unwrap();
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(None));
            std::fs::remove_file(vault.password_path()).unwrap();
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(None));

            vault.store(TYPESAFE_KEY, "again", &legacy).unwrap();
            assert_eq!(vault.load(TYPESAFE_KEY, &legacy), Ok(Some("again".into())));
        }
    }
}
