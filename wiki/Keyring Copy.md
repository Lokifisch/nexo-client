# Keyring Copy

Every save also writes `accounts.kc.dat`, encrypted under a random 32-byte key stored in the OS keyring (service `nexomod`, account `accounts-key`) through `secret-tool`, `security` or PowerShell, deliberately not a keyring crate (`keychain.rs`). It is read only when the hardware-keyed file will not decrypt after a GPU or board swap. Only the Linux path has been run. Companion of [[Shared Account Store]] and [[Account Store]]; used by [[Microsoft Accounts]].
