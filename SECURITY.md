# Security

## Reporting a problem

[Open an issue](https://github.com/Subham-Maity/agent-power-guard/issues). If the problem could harm users, leave out the details and only ask for a private contact.

## How access is protected

- **Only this PC, until you say otherwise.** Requests from other devices are refused with `403` until you switch on **Allow other devices** under **Phone and web**.
- **A key for every request.** All `/api/*` addresses need a random 256-bit key, which is made on the first start. Treat `api_token.txt`, the link and the QR code like a password. **New key** signs every device out.
- **Guessing is slowed down.** After 10 wrong keys in a minute an address is locked out for a while.
- **Other websites stay out.** The `Host` header is checked against DNS rebinding. Requests from other websites are refused while other devices are not allowed.
- **Outside your home** use a VPN or Tailscale, because the page uses plain HTTP.

## Your data

- No telemetry. The app talks to the message services you set up, to GitHub if you allow updates, and to the model you choose for suggestions.
- Settings, history and keys are stored only on your PC. See [where data is stored](docs/INSTALLATION.md#where-data-is-stored).
- The insights record the names of programs and how much they use, hour by hour, for about a year. No window titles, files or web pages. You can switch this off or delete it on the dashboard.
- The timeline records when you used the PC, which programs kept it awake or were busy, and when it slept. You can switch this off or delete it under **History**.
- Of agent sessions, only the time of the last change is read, never the text. Connected tools send the name of the event, a session number and the number of their process.
- **Connect** adds one entry to the settings file of a tool and keeps a copy of the old file. **Disconnect** takes only that entry out.

## Downloads

All files are built from this repository by GitHub Actions. `SHA256SUMS.txt` in every release has the checksums. The files are not signed with a paid certificate.

The app runs as a normal user. Only **Restart USB** needs administrator rights, and your system asks you each time. For that moment, the same program is started once more, looks at the devices again by itself, restarts the ones you chose and ends. It refuses drives, phones and battery backups whatever it is told. It cannot be started from the web page or the phone.
