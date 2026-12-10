//! Login, pages and CSRF guard through the router.

mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use tower::ServiceExt;

async fn app() -> (axum::Router, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = common::rustic_config("/nonexistent", "x", tmp.path());
    let s = common::state(tmp.path(), cfg).await;
    (easy_rustic::web::router(s), tmp)
}

fn form(uri: &str, body: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header("sec-fetch-site", "same-origin")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn login(app: &axum::Router) -> String {
    let resp = app
        .clone()
        .oneshot(form("/login", &format!("password={}", common::PASSWORD)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let c = resp.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .to_string();
    assert!(c.contains("HttpOnly") && c.contains("SameSite=Strict") && c.contains("Secure"));
    c.split(';').next().unwrap().to_string()
}

/// Without a public URL, `Secure` follows the request: set behind a TLS
/// proxy, left out for plain `http://` in the LAN (else login would loop).
#[tokio::test]
async fn secure_cookie_follows_request_without_public_url() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = common::rustic_config("/nonexistent", "x", tmp.path());
    let mut s = common::state(tmp.path(), cfg).await;
    let mut c = (*s.cfg).clone();
    c.secure_cookies = None;
    s.cfg = std::sync::Arc::new(c);
    let app = easy_rustic::web::router(s);
    let login_body = format!("password={}", common::PASSWORD);

    let resp = app
        .clone()
        .oneshot(form("/login", &login_body))
        .await
        .unwrap();
    let c = resp.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(c.contains("HttpOnly") && !c.contains("Secure"), "{c}");

    let mut req = form("/login", &login_body);
    req.headers_mut()
        .insert("x-forwarded-proto", "https".parse().unwrap());
    let resp = app.oneshot(req).await.unwrap();
    let c = resp.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(c.contains("Secure"), "{c}");
}

async fn body(resp: axum::response::Response) -> String {
    let b = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    String::from_utf8(b.to_vec()).unwrap()
}

#[tokio::test]
async fn pages_need_login() {
    let (app, _t) = app().await;
    let resp = app
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers()[header::LOCATION], "/login");

    let resp = app
        .clone()
        .oneshot(form("/login", "password=falsch"))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    assert!(body(resp).await.contains("Das Passwort stimmt nicht"));

    let health = app
        .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
}

#[tokio::test]
async fn overview_after_login() {
    let (app, _t) = app().await;
    let cookie = login(&app).await;
    let resp = app
        .clone()
        .oneshot(
            Request::get("/")
                .header(header::COOKIE, format!("{cookie}; theme=dark"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = body(resp).await;
    assert!(html.contains(r#"<html lang="de" data-theme="dark">"#));
    assert!(html.contains("Jetzt sichern"));
    assert!(html.contains("Gesicherte Daten"));
}

#[tokio::test]
async fn cross_site_posts_are_blocked() {
    let (app, _t) = app().await;
    let cookie = login(&app).await;
    let req = Request::post("/backup")
        .header(header::COOKIE, cookie)
        .header("sec-fetch-site", "cross-site")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

fn get(uri: &str, cookie: &str) -> Request<Body> {
    Request::get(uri)
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap()
}

fn authed_form(uri: &str, body: &str, cookie: &str) -> Request<Body> {
    let mut r = form(uri, body);
    r.headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    r
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[tokio::test]
async fn m2_pages_render() {
    let (app, _t) = app().await;
    let c = login(&app).await;
    for p in [
        "/quellen",
        "/quellen/neu",
        "/quellen/ordner",
        "/einstellungen",
        "/home-assistant",
        "/verlauf",
        "/fragmente/speicher",
        "/zurueckholen",
        "/aufbewahrung",
        "/aufbewahrung?vorlage=2&d=3",
    ] {
        let resp = app.clone().oneshot(get(p, &c)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{p}");
    }
}

#[tokio::test]
async fn sources_stay_inside_the_mounted_root() {
    let (app, t) = app().await;
    let c = login(&app).await;
    let fotos = t.path().join("Fotos");
    std::fs::create_dir(&fotos).unwrap();
    std::fs::create_dir(fotos.join("2026")).unwrap();

    let resp = app
        .clone()
        .oneshot(authed_form(
            "/quellen/neu",
            "name=Etc&path=%2Fetc&enabled=1",
            &c,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(body(resp).await.contains("außerhalb"));

    let path = enc(&fotos.display().to_string());
    let resp = app
        .clone()
        .oneshot(authed_form(
            "/quellen/neu",
            &format!("name=Fotos&path={path}&enabled=1"),
            &c,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let list = body(app.clone().oneshot(get("/quellen", &c)).await.unwrap()).await;
    assert!(list.contains("Fotos") && list.contains("1 Quelle"));

    let browse = body(
        app.clone()
            .oneshot(get(&format!("/quellen/ordner?pfad={path}"), &c))
            .await
            .unwrap(),
    )
    .await;
    assert!(browse.contains("2026"));
    let escape = body(
        app.clone()
            .oneshot(get("/quellen/ordner?pfad=%2Fetc", &c))
            .await
            .unwrap(),
    )
    .await;
    assert!(!escape.contains("hosts") && escape.contains("Fotos"));
}

#[tokio::test]
async fn mqtt_password_is_never_shown() {
    let (app, _t) = app().await;
    let c = login(&app).await;
    let resp = app
        .clone()
        .oneshot(authed_form(
            "/einstellungen/mqtt",
            "host=192.168.1.10&port=1883&username=rustic&password=geheim-123",
            &c,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let page = body(
        app.clone()
            .oneshot(get("/einstellungen", &c))
            .await
            .unwrap(),
    )
    .await;
    assert!(page.contains("gesetzt ✓") && page.contains("192.168.1.10"));
    assert!(!page.contains("geheim-123"));

    let resp = app
        .clone()
        .oneshot(authed_form(
            "/einstellungen/zeitplan",
            "mode=custom&cron=kaputt",
            &c,
        ))
        .await
        .unwrap();
    assert!(
        resp.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .contains("fehler")
    );
}

#[tokio::test]
async fn rules_accept_empty_numbers() {
    let (app, _t) = app().await;
    let c = login(&app).await;
    let resp = app
        .clone()
        .oneshot(authed_form(
            "/home-assistant/regeln",
            "no_backup=1&no_backup_hours=&storage=1&storage_pct=300",
            &c,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn bandwidth_limit_is_validated() {
    let (app, _t) = app().await;
    let c = login(&app).await;
    let post = |v: &str| authed_form("/einstellungen/bandbreite", &format!("mbit={v}"), &c);
    let resp = app.clone().oneshot(post("20")).await.unwrap();
    assert!(
        resp.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .contains("gespeichert")
    );
    let page = body(
        app.clone()
            .oneshot(get("/einstellungen", &c))
            .await
            .unwrap(),
    )
    .await;
    assert!(page.contains("value=\"20\""));
    let resp = app.clone().oneshot(post("schnell")).await.unwrap();
    assert!(
        resp.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .contains("fehler=bandbreite")
    );
    let resp = app.clone().oneshot(post("")).await.unwrap();
    assert!(
        resp.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .contains("gespeichert")
    );
    let page = body(
        app.clone()
            .oneshot(get("/einstellungen", &c))
            .await
            .unwrap(),
    )
    .await;
    assert!(page.contains("placeholder=\"unbegrenzt\""));
    assert!(!page.contains("value=\"20\""));
}

#[tokio::test]
async fn pages_are_english_on_request() {
    let (app, _t) = app().await;
    let resp = app
        .clone()
        .oneshot(
            Request::get("/login")
                .header(header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(body(resp).await.contains(r#"<html lang="en""#));

    let session = login(&app).await;
    let resp = app
        .clone()
        .oneshot(authed_form("/sprache", "lang=en", &session))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let lang = resp.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(lang.starts_with("lang=en;"));
    let c = format!("{session}; lang=en");

    let words = [" und ", " der ", " die ", " das ", "Quelle", "Speicher"];
    for p in [
        "/",
        "/quellen",
        "/quellen/neu",
        "/quellen/ordner",
        "/einstellungen",
        "/home-assistant",
        "/verlauf",
        "/fragmente/speicher",
        "/zurueckholen",
        "/aufbewahrung",
    ] {
        let resp = app.clone().oneshot(get(p, &c)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{p}");
        let html = body(resp).await;
        // Language names in the switcher are the only German allowed.
        let html = html.replace("Deutsch", "");
        assert!(
            !html.contains(['ä', 'ö', 'ü', 'ß']),
            "{p}: umlaut in {html}"
        );
        let text = html
            .split('<')
            .filter_map(|s| s.split_once('>').map(|(_, t)| t))
            .collect::<Vec<_>>()
            .join(" ");
        for w in words {
            assert!(!text.contains(w), "{p}: {w:?} in {text}");
        }
    }
}

#[tokio::test]
async fn storage_target_is_set_up_in_the_ui() {
    let tmp = tempfile::tempdir().unwrap();
    let s = common::unconfigured(tmp.path()).await;
    let app = easy_rustic::web::router(s.clone());
    let c = login(&app).await;
    let home = body(app.clone().oneshot(get("/", &c)).await.unwrap()).await;
    assert!(home.contains("Noch kein Speicherziel"), "{home}");
    assert!(home.contains("/einstellungen#speicherziel"));

    let resp = app
        .clone()
        .oneshot(authed_form(
            "/einstellungen/speicherziel",
            "endpoint=s3.example.com&bucket=sb_project_SBI-1&path=x",
            &c,
        ))
        .await
        .unwrap();
    assert_eq!(
        resp.headers()[header::LOCATION],
        "/einstellungen?fehler=bucket"
    );

    let form = "endpoint=https%3A%2F%2Fs3.example.com%2F&bucket=backup&path=%2Fnas%2F\
                &access_key_id=AKID&secret_access_key=geheim-s3&password=";
    let resp = app
        .clone()
        .oneshot(authed_form("/einstellungen/speicherziel", form, &c))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    let page = body(resp).await;
    let stored = s.settings.get().storage;
    let pw = stored.password.clone().unwrap();
    assert!(pw.len() >= 30 && page.contains(&pw));
    assert_eq!(
        stored.repository().unwrap(),
        "s3:https://s3.example.com/backup/nas"
    );
    let r = s.rustic().unwrap();
    assert_eq!(r.s3.secret_access_key.unwrap().0, "geheim-s3");
    assert_eq!(s.target_name(), "s3.example.com");

    // Saving again keeps password and secret and shows neither.
    let resp = app
        .clone()
        .oneshot(authed_form(
            "/einstellungen/speicherziel",
            "endpoint=s3.example.com&bucket=backup&path=nas&access_key_id=AKID",
            &c,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(s.settings.get().storage, stored);
    let page = body(app.oneshot(get("/einstellungen", &c)).await.unwrap()).await;
    assert!(!page.contains(&pw) && !page.contains("geheim-s3"));
    assert!(page.contains(r#"value="AKID""#));
}

#[tokio::test]
async fn backup_without_target_leads_to_the_form() {
    let tmp = tempfile::tempdir().unwrap();
    let s = common::unconfigured(tmp.path()).await;
    let app = easy_rustic::web::router(s.clone());
    let c = login(&app).await;
    let resp = app.oneshot(authed_form("/backup", "", &c)).await.unwrap();
    assert_eq!(
        resp.headers()[header::LOCATION],
        "/einstellungen#speicherziel"
    );
    assert_eq!(easy_rustic::db::jobs::queued_count(&s.db).await.unwrap(), 0);
}

#[tokio::test]
async fn second_copy_is_set_up_in_the_ui() {
    let tmp = tempfile::tempdir().unwrap();
    let s = common::unconfigured(tmp.path()).await;
    let app = easy_rustic::web::router(s.clone());
    let c = login(&app).await;
    let post = |form: &str| {
        app.clone()
            .oneshot(authed_form("/einstellungen/zweitkopie", form, &c))
    };
    let location = |r: axum::response::Response| r.headers()[header::LOCATION].clone();

    // Needs the main target first (its password opens the copy).
    let r = post("enabled=1&kind=local&local_path=%2Fbackup")
        .await
        .unwrap();
    assert_eq!(location(r), "/einstellungen?fehler=kopie-haupt");
    app.clone()
        .oneshot(authed_form(
            "/einstellungen/speicherziel",
            "kind=local&local_path=%2Fdata%2Frepo&password=ein-langes-passwort",
            &c,
        ))
        .await
        .unwrap();

    let r = post("enabled=1&kind=local&local_path=").await.unwrap();
    assert_eq!(location(r), "/einstellungen?fehler=kopie-unvollstaendig");
    let r = post("enabled=1&kind=local&local_path=%2Fdata%2Frepo%2F")
        .await
        .unwrap();
    assert_eq!(location(r), "/einstellungen?fehler=kopie-gleich");
    let r = post("enabled=1&kind=rest&rest_url=nas2%3A8000%2Fr&rest_user=u&rest_password=p%40w")
        .await
        .unwrap();
    assert_eq!(
        location(r),
        "/einstellungen?gespeichert=zweitkopie#zweitkopie"
    );
    let copy = s.settings.get().copy;
    assert!(copy.enabled);
    assert_eq!(
        copy.target.repository().unwrap(),
        "rest:http://u:p%40w@nas2:8000/r"
    );
    let r = s.cfg.rustic_copy(&s.settings.get()).unwrap();
    assert_eq!(r.password.0, "ein-langes-passwort");

    let page = body(
        app.clone()
            .oneshot(get("/einstellungen", &c))
            .await
            .unwrap(),
    )
    .await;
    assert!(page.contains("Zweitkopie") && !page.contains("p@w"));

    // Switching off keeps the fields.
    post("kind=rest&rest_url=nas2%3A8000%2Fr&rest_user=u")
        .await
        .unwrap();
    let copy = s.settings.get().copy;
    assert!(!copy.enabled && copy.target.rest_password.is_some());
    assert!(s.cfg.rustic_copy(&s.settings.get()).is_none());
}
