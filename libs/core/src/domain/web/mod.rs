pub mod ports;

use std::fmt;

use url::Url;

pub const URL_MAX_CHARS: usize = 2_000;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageUrl(Url);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PageUrlError {
    #[error("this is not a valid URL")]
    Malformed,
    #[error("the URL is too long")]
    TooLong,
    #[error("only https addresses can be read")]
    NotHttps,
    #[error("only the usual https port can be read")]
    OtherPort,
    #[error("an address cannot carry a user name or a password")]
    Credentials,
}

impl PageUrl {
    pub fn as_url(&self) -> &Url {
        &self.0
    }

    pub fn join(&self, reference: &str) -> Result<Self, PageUrlError> {
        self.0
            .join(reference)
            .map_err(|_| PageUrlError::Malformed)?
            .try_into()
    }
}

impl TryFrom<Url> for PageUrl {
    type Error = PageUrlError;

    fn try_from(mut url: Url) -> Result<Self, Self::Error> {
        if url.as_str().len() > URL_MAX_CHARS {
            return Err(PageUrlError::TooLong);
        }
        if url.scheme() != "https" {
            return Err(PageUrlError::NotHttps);
        }
        if url.port().is_some() {
            return Err(PageUrlError::OtherPort);
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(PageUrlError::Credentials);
        }
        url.set_fragment(None);
        Ok(Self(url))
    }
}

impl TryFrom<&str> for PageUrl {
    type Error = PageUrlError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Url::parse(value.trim())
            .map_err(|_| PageUrlError::Malformed)?
            .try_into()
    }
}

impl fmt::Display for PageUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub url: Url,
    pub status: u16,
    pub text: String,
    pub links: Vec<PageLink>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLink {
    pub label: String,
    pub url: Url,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PageError {
    #[error("the address is not public")]
    NotPublic,
    #[error("a redirect was not followed: {0}")]
    Redirect(PageUrlError),
    #[error("the page redirects too many times")]
    TooManyRedirects,
    #[error("the site did not answer in time")]
    Timeout,
    #[error("the content is not text ({0})")]
    NotText(String),
    #[error("the site could not be read: {0}")]
    Unreachable(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_public_https_address_is_kept_without_its_fragment() {
        let url = PageUrl::try_from(" https://exemple.fr/mentions?a=1#top ").unwrap();
        assert_eq!(url.to_string(), "https://exemple.fr/mentions?a=1");
        assert!(PageUrl::try_from("https://exemple.fr:443/").is_ok());
    }

    #[test]
    fn an_address_that_is_not_plain_https_is_refused() {
        for (address, refusal) in [
            ("exemple.fr", PageUrlError::Malformed),
            ("http://exemple.fr/", PageUrlError::NotHttps),
            ("file:///etc/passwd", PageUrlError::NotHttps),
            ("https://exemple.fr:8443/", PageUrlError::OtherPort),
            ("https://ann:pw@exemple.fr/", PageUrlError::Credentials),
            ("https://ann@exemple.fr/", PageUrlError::Credentials),
        ] {
            assert_eq!(PageUrl::try_from(address), Err(refusal), "{address}");
        }
        let long = format!("https://exemple.fr/{}", "a".repeat(URL_MAX_CHARS));
        assert_eq!(PageUrl::try_from(long.as_str()), Err(PageUrlError::TooLong));
    }

    #[test]
    fn a_redirect_is_held_to_the_same_rules() {
        let page = PageUrl::try_from("https://exemple.fr/a/b").unwrap();
        assert_eq!(
            page.join("../c").unwrap().to_string(),
            "https://exemple.fr/c"
        );
        assert_eq!(page.join("http://exemple.fr/"), Err(PageUrlError::NotHttps));
    }
}
