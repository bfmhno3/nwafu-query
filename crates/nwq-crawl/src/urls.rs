//! URL normalization and pagination rules.

use std::collections::HashSet;

use url::Url;

const OLD: &str = "nwsuaf.edu.cn";
const NEW: &str = "nwafu.edu.cn";

/// Canonical form: https, `nwafu.edu.cn` domain, no fragment.
pub fn normalize(mut url: Url) -> Url {
    if url.scheme() == "http" {
        let _ = url.set_scheme("https");
    }
    let new_host = url.host_str().and_then(|h| {
        if h == OLD {
            Some(NEW.to_owned())
        } else {
            h.strip_suffix(".nwsuaf.edu.cn")
                .map(|prefix| format!("{prefix}.{NEW}"))
        }
    });
    if let Some(h) = new_host {
        let _ = url.set_host(Some(&h));
    }
    url.set_fragment(None);
    url
}

/// Page `n` of a list (0 = the list URL itself).
pub fn page_url(list: &Url, pattern: &str, n: u32) -> Option<Url> {
    if n == 0 {
        return Some(list.clone());
    }
    list.join(&pattern.replace("{n}", &n.to_string())).ok()
}

/// Whether the URL is on a site whose detail pages we can parse.
/// Call only on normalized URLs.
pub fn has_detail(url: &Url, list_hosts: &HashSet<String>) -> bool {
    url.host_str()
        .is_some_and(|h| h == NEW || h.ends_with(".nwafu.edu.cn") || list_hosts.contains(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn normalizes() {
        assert_eq!(
            normalize(u("http://JiaoWu.NWSUAF.edu.cn/a.htm#x")).as_str(),
            "https://jiaowu.nwafu.edu.cn/a.htm"
        );
        assert_eq!(
            normalize(u("https://mp.weixin.qq.com/s/x")).as_str(),
            "https://mp.weixin.qq.com/s/x"
        );
        assert_eq!(
            normalize(u("https://a.nwafu.edu.cn/docs//x.pdf")).as_str(),
            "https://a.nwafu.edu.cn/docs//x.pdf"
        );
    }

    #[test]
    fn pages() {
        let l = u("https://cie.nwafu.edu.cn/dtytz/tzgg/index.htm");
        assert_eq!(page_url(&l, "index{n}.htm", 0).unwrap(), l);
        assert_eq!(
            page_url(&l, "index{n}.htm", 2).unwrap().as_str(),
            "https://cie.nwafu.edu.cn/dtytz/tzgg/index2.htm"
        );
        let l = u("https://cie.nwafu.edu.cn/dtytz/tzgg/");
        assert_eq!(
            page_url(&l, "index{n}.htm", 1).unwrap().as_str(),
            "https://cie.nwafu.edu.cn/dtytz/tzgg/index1.htm"
        );
    }

    #[test]
    fn detail_hosts() {
        let hosts = HashSet::new();
        assert!(has_detail(&u("https://gs.nwafu.edu.cn/x.htm"), &hosts));
        assert!(!has_detail(&u("https://mp.weixin.qq.com/s/x"), &hosts));
        let hosts = HashSet::from(["other.edu.cn".to_owned()]);
        assert!(has_detail(&u("https://other.edu.cn/x"), &hosts));
    }
}
