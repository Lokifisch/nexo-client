# Server Hosting

`nexo-core/src/hosting/` plus the screens `hosting`, `server_wizard`, `server_dashboard`. A five-step wizard builds Paper, vanilla or Fabric servers with Modrinth add-ons ([[Modrinth Browser]]); a setup screen, then a dashboard with CPU and RAM graph, filtered console, players and a `server.properties` form. Records live under `<data>/servers/`, deliberately separate from the mod-shared [[Paper Server Registry]].

A public address comes from [[Relay Tunnel]]. Related: [[Paper Servers]], [[Server Ping]], and on the mod side [[LAN Tunnel]] and [[Paper Server Hosting]]. Paper servers get spark's profiler switched off because it aborted the JVM on Java 27.
