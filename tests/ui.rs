//! Login, pages and CSRF guard through the router.

mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use tower::ServiceExt;

async fn app() -> (axum::Router, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let restic = common::restic_config("/nonexistent", "x", tmp.path());
    let s = common::state(tmp.path(), restic).await;
    (easy_restic::web::router(s), tmp)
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
