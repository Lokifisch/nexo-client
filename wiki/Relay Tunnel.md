# Relay Tunnel

`hosting/tunnel.rs`: a fresh quinn implementation that gives hosted servers a public three-word address on Nexo's own relay (wildcard SRV to UDP 25570). It lives only while the launcher runs. Since 0.12.1 it no longer asks e4mc's broker, so a tampered broker reply cannot redirect it. Used by [[Server Hosting]] and [[Paper Servers]]; the in-game twin is [[LAN Tunnel]]. Tested end to end by the live hosting test ([[Client Testing]]).
