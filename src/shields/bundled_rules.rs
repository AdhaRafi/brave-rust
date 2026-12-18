//! Compact curated starter filter list in Adblock Plus / EasyList syntax.
//!
//! Used immediately on first launch (offline, zero network latency) and as a
//! baseline merged with or replaced by cached EasyList + EasyPrivacy snapshots.

/// Curated ad, tracker, telemetry, and fingerprinting network rules.
///
/// Categorized into ad networks and tracker/analytics networks so callers and
/// unit tests have reliable offline coverage out of the box.
pub const BUNDLED_RULES: &str = r#"! Title: Brave-Rust Bundled Starter Shields List
! Description: Compact curated ad & tracker rules for instant offline protection

! === Major Ad Networks ===
||doubleclick.net^
||googlesyndication.com^
||googleadservices.com^
||googletagservices.com^
||adservice.google.com^
||pagead2.googlesyndication.com^
||tpc.googlesyndication.com^
||adnxs.com^
||adsrvr.org^
||amazon-adsystem.com^
||aax.amazon-adsystem.com^
||criteo.com^
||criteo.net^
||pubmatic.com^
||rubiconproject.com^
||openx.net^
||casalemedia.com^
||indexww.com^
||smartadserver.com^
||yieldmo.com^
||sharethrough.com^
||triplelift.com^
||33across.com^
||media.net^
||taboola.com^
||outbrain.com^
||mgid.com^
||revcontent.com^
||zedo.com^
||adroll.com^
||bidswitch.net^
||serving-sys.com^
||flashtalking.com^
||moatads.com^
||adsafeprotected.com^
||doubleverify.com^
||teads.tv^
||spotxchange.com^
||lijit.com^
||sovrn.com^
||adform.net^
||adcolony.com^
||unityads.unity3d.com^
||applovin.com^
||vungle.com^
||inmobi.com^
||mopub.com^
||popads.net^
||popcash.net^
||propellerads.com^
||exoclick.com^
||juicyads.com^
||trafficjunky.net^
||advertising.com^
||adtechus.com^
||turn.com^
||mathtag.com^
||rlcdn.com^
||bluekai.com^
||krxd.net^
||exelator.com^
||demdex.net^
||omtrdc.net^
||2mdn.net^
||fwmrm.net^
||innovid.com^
||celtra.com^
||gumgum.com^
||kargo.com^
||nativo.com^
||zemanta.com^
||dianomi.com^
||plista.com^
||carbonads.net^
||buysellads.com^

! === Analytics, Trackers & Pixels ===
||google-analytics.com^
||ssl.google-analytics.com^
||analytics.google.com^
||googletagmanager.com^
||stats.g.doubleclick.net^
||connect.facebook.net/en_US/fbevents.js
||facebook.com/tr^
||facebook.net/signals/^
||analytics.tiktok.com^
||ads.tiktok.com^
||pixel.tapad.com^
||px.ads.linkedin.com^
||snap.licdn.com^
||ads-twitter.com^
||static.ads-twitter.com^
||analytics.twitter.com^
||t.co/i/adsct^
||bat.bing.com^
||clarity.ms^
||hotjar.com^
||static.hotjar.com^
||mouseflow.com^
||fullstory.com^
||logrocket.com^
||smartlook.com^
||crazyegg.com^
||luckyorange.com^
||mixpanel.com^
||api.mixpanel.com^
||segment.io^
||api.segment.io^
||cdn.segment.com^
||amplitude.com^
||api.amplitude.com^
||heapanalytics.com^
||kissmetrics.com^
||optimizely.com^
||cdn.optimizely.com^
||vwo.com^
||dev.visualwebsiteoptimizer.com^
||scorecardresearch.com^
||quantserve.com^
||quantcount.com^
||chartbeat.com^
||chartbeat.net^
||parsely.com^
||newrelic.com^
||bam.nr-data.net^
||js-agent.newrelic.com^
||sentry-cdn.com^
||bugsnag.com^
||branch.io^
||app.link^
||appsflyer.com^
||adjust.com^
||kochava.com^
||singular.net^
||braze.com^
||onesignal.com^
||hubspot.com/hs-scripts^
||js.hs-analytics.net^
||js.hs-banner.com^
||js.hsadspixel.net^
||marketo.net^
||munchkin.marketo.net^
||pardot.com^
||pi.pardot.com^
||mc.yandex.ru^
||metrika.yandex.ru^
||hm.baidu.com^
||pos.baidu.com^
||cnzz.com^
||umeng.com^
||pixel.wp.com^
||stats.wp.com^
||b.scorecardresearch.com^
||sb.scorecardresearch.com^
||cdn.mxpnl.com^
||pendo.io^
||intercom.io^
||widget.intercom.io^
||drift.com^
||fingerprintjs.com^
||fpnpmcdn.net^
||iovation.com^
||threatmetrix.com^
||adeventtracker.spotify.com^

! === Spotify Web Player DRM & Playback Allowlist ===
@@||*spclient*.spotify.com/widevine-license/$domain=open.spotify.com
@@||*spclient*.spotify.com/melody/$domain=open.spotify.com
@@||*spclient*.spotify.com/storage-resolve/$domain=open.spotify.com
@@||*spclient*.spotify.com/track-playback/$domain=open.spotify.com
@@||*spclient*.spotify.com/connect-state/$domain=open.spotify.com
@@||*spclient*.spotify.com/color-lyrics/$domain=open.spotify.com
@@||audio-ak-spotify-com.akamaized.net^$domain=open.spotify.com
@@||*.scdn.co^$domain=open.spotify.com
@@||*.spotifycdn.com^$domain=open.spotify.com

! === Common Ad/Tracking URL Patterns (third-party) ===
/pagead/js/adsbygoogle.js$script
/pagead/ads?$third-party
/gtag/js?$script,third-party
/analytics.js$script,third-party
/fbevents.js$script,third-party
/prebid.js$script,third-party
/gpt.js$script,third-party
/ads/pixel?$third-party
/beacon.min.js$script,third-party
"#;

/// Tracker/analytics host substrings used to classify blocked requests into
/// `Tracker` vs `Ad` for per-category shield stats.
pub const TRACKER_HOST_HINTS: &[&str] = &[
    "google-analytics.com",
    "analytics.google.com",
    "googletagmanager.com",
    "facebook.com",
    "facebook.net",
    "connect.facebook.net",
    "analytics.tiktok.com",
    "px.ads.linkedin.com",
    "snap.licdn.com",
    "analytics.twitter.com",
    "bat.bing.com",
    "clarity.ms",
    "hotjar.com",
    "mouseflow.com",
    "fullstory.com",
    "logrocket.com",
    "smartlook.com",
    "crazyegg.com",
    "luckyorange.com",
    "mixpanel.com",
    "segment.io",
    "segment.com",
    "amplitude.com",
    "heapanalytics.com",
    "kissmetrics.com",
    "optimizely.com",
    "scorecardresearch.com",
    "quantserve.com",
    "quantcount.com",
    "chartbeat.com",
    "chartbeat.net",
    "parsely.com",
    "newrelic.com",
    "nr-data.net",
    "appsflyer.com",
    "adjust.com",
    "branch.io",
    "hs-analytics.net",
    "hsadspixel.net",
    "marketo.net",
    "pardot.com",
    "mc.yandex.ru",
    "metrika.yandex.ru",
    "hm.baidu.com",
    "stats.wp.com",
    "pixel.wp.com",
    "fingerprintjs.com",
    "demdex.net",
    "omtrdc.net",
    "bluekai.com",
    "krxd.net",
    "rlcdn.com",
    "tapad.com",
    "pendo.io",
];

/// Return the bundled starter filter lines as an iterator.
pub fn bundled_rule_lines() -> impl Iterator<Item = &'static str> {
    BUNDLED_RULES.lines()
}

/// Heuristic classification of a blocked URL as a tracker (true) vs ad (false).
///
/// Zero-allocation ASCII case-insensitive scan so the hot path never allocates
/// a lowercased copy of the URL.
pub fn is_likely_tracker_url(url: &str) -> bool {
    let haystack = url.as_bytes();
    if TRACKER_HOST_HINTS
        .iter()
        .any(|hint| contains_ascii_ignore_case(haystack, hint.as_bytes()))
    {
        return true;
    }
    const PATH_HINTS: &[&[u8]] = &[
        b"analytics",
        b"tracker",
        b"telemetry",
        b"pixel",
        b"beacon",
        b"fbevents",
        b"/tr?",
    ];
    PATH_HINTS
        .iter()
        .any(|hint| contains_ascii_ignore_case(haystack, hint))
}

#[inline]
fn contains_ascii_ignore_case(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    let first = needle[0];
    let limit = haystack.len() - needle.len();
    for i in 0..=limit {
        if haystack[i].eq_ignore_ascii_case(&first)
            && haystack[i..i + needle.len()].eq_ignore_ascii_case(needle)
        {
            return true;
        }
    }
    false
}
