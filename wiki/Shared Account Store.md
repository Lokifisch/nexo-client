# Shared Account Store

`shared_store.rs`: account tokens are AES-256-GCM encrypted (file mode 0600) with a key derived by `hwkey.rs` from CPU, board and GPU identifiers, exactly like the mod ([[Account Store]]). The key's inputs are not secret, so this stops a copied file, not a process running as the user. A second keyring-protected copy exists: [[Keyring Copy]]. Used by [[Microsoft Accounts]]. The spec doc (`SHARED-ACCOUNT-STORE.md`) still says the launcher side is missing; that is stale.
