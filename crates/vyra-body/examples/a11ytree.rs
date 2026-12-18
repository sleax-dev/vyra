//! Geliştirme aracı: bir uygulamanın erişilebilirlik ağacını (rol, ad, durum sayısı) döker.
use atspi::{connection::AccessibilityConnection, proxy::accessible::AccessibleProxy};
fn main() {
    let want = std::env::args().nth(1).unwrap_or_default().to_lowercase();
    zbus::block_on(async {
        let a = AccessibilityConnection::new().await.unwrap();
        let c = a.connection();
        let root = a.root_accessible_on_registry().await.unwrap();
        for app in root.get_children().await.unwrap() {
            let p = AccessibleProxy::builder(c)
                .destination(app.name_as_str().unwrap().to_owned())
                .unwrap()
                .path(app.path_as_str().to_owned())
                .unwrap()
                .build()
                .await
                .unwrap();
            let name = p.name().await.unwrap_or_default();
            if !name.to_lowercase().contains(&want) {
                continue;
            }
            println!("APP {name}");
            dump(c, p, 0).await;
        }
    });
}
fn dump<'a>(
    c: &'a zbus::Connection,
    p: AccessibleProxy<'a>,
    d: usize,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + 'a>> {
    Box::pin(async move {
        if d > 8 {
            return;
        }
        let role = p
            .get_role()
            .await
            .map(|r| format!("{r:?}"))
            .unwrap_or("?".into());
        let st = p
            .get_state()
            .await
            .map(|s| format!("{s:?}"))
            .unwrap_or("?".into());
        println!(
            "{}{} {:?} [{}]",
            "  ".repeat(d),
            role,
            p.name().await.unwrap_or_default(),
            st.chars().take(80).collect::<String>()
        );
        for ch in p.get_children().await.unwrap_or_default() {
            let cp = AccessibleProxy::builder(c)
                .destination(ch.name_as_str().unwrap().to_owned())
                .unwrap()
                .path(ch.path_as_str().to_owned())
                .unwrap()
                .build()
                .await
                .unwrap();
            dump(c, cp, d + 1).await;
        }
    })
}
