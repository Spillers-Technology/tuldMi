# Desktop updates

Settings → Updates shows the installed version. The deliberate **Check now** action opens the desktop downloads
section of the tuldMi product site in the system browser. Follow the platform's release notes and installation
instructions. The browser shares ordinary connection metadata with the product site and with GitHub if you follow
a release link. The screen itself never downloads a package. Opening Settings does not check for updates or send
an inventory, identifier, or library content.

| Installation | Candidate update path | Prerequisite for unattended installation |
|---|---|---|
| macOS Intel and Apple Silicon | Select the desktop download for your macOS release and follow the documented library backup and install procedure | Developer ID distribution signing and notarization, a verified N→N+1 upgrade preserving consent and Keychain access |
| Windows | Select the supported signed installer for your existing package and variant | Trusted publisher and same-variant package verified across an actual upgrade and recovery |
| Linux | Use your package manager where applicable or follow the desktop preview package instructions | Verified same-variant package, retention of library access, and ownership of install path by the updater |

## Signed feed design

Tauri v2's updater can check a static target map and verify a bundle signature against the embedded public key.
Treat that bundle signature as artifact validation. Authenticate release metadata before consuming an offered
version, source URL, or release notes. A version-specific desktop feed must bind product identity, expiry,
OS and architecture, minimum OS, installer type, runtime variant, size, and artifact digest. Preserve
publisher verification and use independent signing keys for tuldMi and rsRewind. Compare the accepted version
to both the running version and latest trusted release already seen. Use a narrowly scoped publication job
that runs after the public desktop release and verifies immutable advertised assets. The product site's ordinary
Jekyll rebuild must carry forward the last valid signed feed. Exclude phone, companion, draft and preview releases
from the stable desktop selection. [Tauri updater documentation](https://v2.tauri.app/plugin/updater/)

The feed and signing keys have not been provisioned for this candidate. Before release, document the stable
URL under the product path, credential custody, rotation with overlapping trust roots, expiry and revocation.
Test with disposable keys. Test cross-product, wrong OS, architecture or variant, stale metadata, wrong publisher,
bad signatures, revoked keys, low disk and network interruption on each supported installer. Keep production
keys independent of Pages and untrusted jobs.

A future **Notify me** mode can opt in to at-most-daily checks with jitter, caching and offline backoff.
**Install automatically** requires separate consent and support for transactional install and recovery. Stage a
verified artifact and wait for a clean user-initiated quit or approved maintenance window with no active recording,
transcription, export or migration. Background work must stop after revocation. Recovery restores the previous
application only if it can read the current library format. Verify that an upgrade preserves capture state,
settings, model choices, permissions and encrypted history. Linux package-managed installs remain under
their package manager.

## Feed tooling prototype

The coordinated candidate includes an offline signed-feed tool under rsRewind's
`release-tools/desktop-feed.py`. It supports a separate tuldMi product identity and independent
Ed25519 keys. It accepts exact versioned Windows CPU or Vulkan packages and desktop universal
Mac ZIPs only on an immutable stable desktop release. Mobile and Phone Link tags are excluded
even when a tag contains a compatible Mac build. The audited Windows desktop release was mutable,
and the current Mac ZIP was published on a mobile release tag. They do not qualify for a trusted
desktop feed. Retain the manual browser path until release provenance, platform validation,
and product-specific key management are in place.

## Production gates

The Pages workflow builds on selected main and pull-request changes and dispatch. Only main outside pull requests may deploy using Pages and OIDC write access. The Mac release job can write release assets after a published release. Neither is currently an authenticated stable-feed publisher.

Reserve `https://spillerstech.us/tuldMi/updates/stable.json`. A separate protected release step must verify a public stable desktop tag, every exact immutable asset, its platform publisher, minimum OS and package variant before signing. Do not use the newest release by date. Never grant signing access to a site build or a pull request. Serialize deployments. Save the authenticated feed with the versioned release and carry forward its last verified bytes on every subsequent site build. Abort a rebuild if it would erase or silently replace that feed.

Ship a successor public key in a trusted installer before retiring its predecessor. Reject expired metadata. For a compromised signer, suspend publication and distribute a separately verified recovery build with a fresh trust root. The failed key cannot authorize its own replacement. Never roll an encrypted library back to fit an older reader. Retain it and require assisted repair if the verified previous binary cannot read it.
