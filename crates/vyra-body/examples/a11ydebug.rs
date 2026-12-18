//! Geliştirme aracı: AT-SPI kayıt defterindeki uygulama adlarını ve pencere sayısını yazar.
use atspi::{proxy::accessible::AccessibleProxy, AccessibilityConnection, State};
use zbus::proxy::CacheProperties;
fn main() {
    zbus::block_on(async {
        let a = AccessibilityConnection::new().await.expect("a11y bus");
        let c = a.connection();
        let root = a.root_accessible_on_registry().await.unwrap();
        let apps = root.get_children().await.unwrap();
        println!("kayıtlı uygulama: {}", apps.len());
        for ap in apps {
            let (Some(b), p) = (ap.name_as_str(), ap.path_as_str()) else {
                continue;
            };
            let px = AccessibleProxy::builder(c)
                .destination(b.to_owned())
                .unwrap()
                .path(p.to_owned())
                .unwrap()
                .cache_properties(CacheProperties::No)
                .build()
                .await
                .unwrap();
            let wins = px.get_children().await.unwrap_or_default();
            let mut active = 0;
            for w in &wins {
                if let (Some(wb), wp) = (w.name_as_str(), w.path_as_str()) {
                    if let Ok(wpx) = AccessibleProxy::builder(c)
                        .destination(wb.to_owned())
                        .unwrap()
                        .path(wp.to_owned())
                        .unwrap()
                        .cache_properties(CacheProperties::No)
                        .build()
                        .await
                    {
                        if wpx
                            .get_state()
                            .await
                            .map(|s| s.contains(State::Active))
                            .unwrap_or(false)
                        {
                            active += 1;
                        }
                    }
                }
            }
            println!(
                "- {:?}: {} pencere, {} etkin",
                px.name().await.unwrap_or_default(),
                wins.len(),
                active
            );
        }
    });
}
