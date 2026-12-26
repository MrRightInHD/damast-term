# Security

Please don't report security problems as a public issue.
Use [private vulnerability reporting](https://github.com/MrRightInHD/damast-term/security/advisories/new) instead,
so the problem can be fixed before it is public.

Helpful to include:

- Damast version and distribution
- What an attacker could do and how (steps, a sample file or command output)

Only the latest release gets security fixes during the beta.

## What Damast stores

- No passwords and no key contents. The SSH manager stores the path of a key, never the key itself.
- AI API keys live in the system keyring (KWallet or GNOME Keyring via Secret Service), not in files.
- Nothing is sent anywhere unless you use a feature that does it: the AI features (only what you select,
  with secrets masked), push notifications from hooks you set up, or links you open.
