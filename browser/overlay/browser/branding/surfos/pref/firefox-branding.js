/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

// Defaults baked into the SurfOS Browser package. Enterprise policies lock
// the same choices. The in-product updater stays off; Tide ships security fixes.

pref("startup.homepage_override_url", "");
pref("startup.homepage_welcome_url", "");
pref("startup.homepage_welcome_url.additional", "");
pref("app.update.enabled", false);
pref("app.update.auto", false);
pref("browser.shell.checkDefaultBrowser", false);
pref("datareporting.healthreport.uploadEnabled", false);
pref("datareporting.policy.dataSubmissionEnabled", false);
pref("toolkit.telemetry.enabled", false);
pref("toolkit.telemetry.unified", false);
pref("toolkit.telemetry.archive.enabled", false);
pref("toolkit.telemetry.server", "");
pref("app.shield.optoutstudies.enabled", false);
pref("app.normandy.enabled", false);
pref("app.normandy.api_url", "");
pref("browser.discovery.enabled", false);
pref("extensions.pocket.enabled", false);
pref("browser.newtabpage.activity-stream.showSponsored", false);
pref("browser.newtabpage.activity-stream.showSponsoredTopSites", false);
pref("browser.newtabpage.activity-stream.feeds.section.topstories", false);
pref("browser.urlbar.suggest.quicksuggest.sponsored", false);
pref("dom.security.https_only_mode", true);
pref("dom.security.https_only_mode_pbm", true);
pref("network.trr.mode", 2);
pref("network.trr.uri", "https://dns.quad9.net/dns-query");
pref("privacy.fingerprintingProtection", true);
pref("privacy.trackingprotection.fingerprinting.enabled", true);
pref("browser.contentblocking.category", "strict");
pref("security.sandbox.content.level", 4);
pref("media.peerconnection.ice.default_address_only", true);
pref("media.peerconnection.ice.no_host", true);
pref("signon.rememberSignons", false);
pref("xpinstall.signatures.required", true);
pref("toolkit.legacyUserProfileCustomizations.stylesheets", true);
pref("devtools.selfxss.count", 5);
