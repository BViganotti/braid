# Security

Braid is a local loopback developer tool. The security model, authentication,
CSP, resource bounds and reporting guidance are documented in
[docs/security.md](docs/security.md).

The short version:

- binds `127.0.0.1` only;
- requires a random capability token for all API data;
- serves original embedded assets under a same-origin CSP;
- treats grammars and inputs as untrusted bounded data, never code;
- has no external runtime dependencies, network clients or file APIs exposed to
  the browser.
