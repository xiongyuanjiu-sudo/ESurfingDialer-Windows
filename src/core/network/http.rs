use std::io::Read;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, CACHE_CONTROL, CONNECTION,
    CONTENT_TYPE, PRAGMA, REFERER, USER_AGENT,
};
use reqwest::redirect::Policy;
use url::Url;

use crate::core::crypto::utils::{md5_hex_lower, sha256_hex_lower};
use crate::core::engine::log_store::LogStore;
use crate::core::protocol::constants;
use crate::core::protocol::state::DialerState;

use super::net_info::parse_ipv4;

#[derive(Debug, Clone)]
pub struct DialerHttpResponse {
    pub body: Vec<u8>,
    pub final_url: Url,
    pub status_code: u16,
    #[allow(dead_code)]
    pub content_type: String,
    pub error_code: String,
    #[allow(dead_code)]
    pub sub_error: String,
}

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("server supplied a dynamic ZSM module (Error-Code={})", .0.error_code)]
    DynamicZsmModule(DialerHttpResponse),
    #[error("{0}")]
    Message(String),
}

#[derive(Clone)]
pub struct DialerHttpClient {
    state: Arc<RwLock<DialerState>>,
    log_store: LogStore,
    local_ipv4: Option<String>,
    client: Client,
    probe_client: Client,
}

impl DialerHttpClient {
    pub fn new(
        state: Arc<RwLock<DialerState>>,
        log_store: LogStore,
        local_ipv4: Option<String>,
    ) -> Result<Self, String> {
        let local_ip = local_ipv4.as_deref().and_then(parse_ipv4);

        let mut builder = Client::builder()
            .no_proxy()
            .cookie_store(true)
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(constants::HTTP_TIMEOUT_SECS))
            .timeout(Duration::from_secs(constants::HTTP_TIMEOUT_SECS + 2));

        let mut probe_builder = Client::builder()
            .no_proxy()
            .cookie_store(true)
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(4));

        if let Some(ip) = local_ip {
            builder = builder.local_address(ip);
            probe_builder = probe_builder.local_address(ip);
        }

        let client = builder
            .build()
            .map_err(|e| format!("failed to build HTTP client: {e}"))?;
        let probe_client = probe_builder
            .build()
            .map_err(|e| format!("failed to build probe HTTP client: {e}"))?;

        Ok(Self {
            state,
            log_store,
            local_ipv4,
            client,
            probe_client,
        })
    }

    pub fn get_following_redirects(
        &self,
        raw_url: &str,
        max_redirects: usize,
        set_referrer: bool,
        browser_headers: bool,
        no_cache: bool,
        use_probe_timeout: bool,
    ) -> Result<DialerHttpResponse, String> {
        let client = if use_probe_timeout {
            &self.probe_client
        } else {
            &self.client
        };
        let mut current_url =
            Url::parse(raw_url).map_err(|e| format!("invalid URL '{raw_url}': {e}"))?;
        let mut previous_url: Option<String> = None;

        for hop in 0..=max_redirects {
            let mut req = client.get(current_url.clone());
            if browser_headers {
                req = req
                    .header(USER_AGENT, constants::PORTAL_USER_AGENT)
                    .header(ACCEPT, constants::PORTAL_ACCEPT)
                    .header(ACCEPT_LANGUAGE, "zh-CN,zh;q=0.9,en;q=0.8");
            } else {
                let (ua, cid) = self.effective_ua_and_client_id();
                req = req
                    .header(USER_AGENT, ua)
                    .header(ACCEPT, constants::REQUEST_ACCEPT)
                    .header("Client-ID", sanitize_header_value(&cid));
            }
            if no_cache {
                req = req
                    .header(CACHE_CONTROL, "no-cache, no-store")
                    .header(PRAGMA, "no-cache")
                    .header(CONNECTION, "close");
            }
            if set_referrer {
                if let Some(ref prev) = previous_url {
                    req = req.header(REFERER, prev);
                }
            }
            if hop > 0 {
                req = self.apply_cdc_headers(req);
            }

            let resp = req
                .send()
                .map_err(|e| format!("HTTP GET {} failed: {e}", safe_url(&current_url)))?;
            self.update_redirect_headers(resp.headers());
            let code = resp.status().as_u16();
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            if (300..400).contains(&code) && hop < max_redirects {
                if let Some(loc) = location.filter(|s| !s.trim().is_empty()) {
                    previous_url = Some(current_url.to_string());
                    current_url = current_url
                        .join(loc.trim())
                        .map_err(|e| format!("invalid redirect location '{loc}': {e}"))?;
                    continue;
                }
            }
            let final_url = resp.url().clone();
            let err_code = header_str(resp.headers(), "Error-Code");
            let sub_error = header_str(resp.headers(), "Sub-Error");
            let content_type = header_str(resp.headers(), "Content-Type");
            let body = read_limited_body(resp)?;
            self.log_response_metadata(&final_url, code, &err_code, &body);
            return Ok(DialerHttpResponse {
                body,
                final_url,
                status_code: code,
                content_type,
                error_code: err_code,
                sub_error,
            });
        }

        Err("redirect loop exceeded".into())
    }

    pub fn post_cctp(
        &self,
        raw_url: &str,
        payload: &str,
        extra_headers: &[(&str, &str)],
    ) -> Result<DialerHttpResponse, HttpError> {
        self.post_cctp_inner(raw_url, payload, extra_headers, false)
    }

    pub fn post_cctp_fast(
        &self,
        raw_url: &str,
        payload: &str,
    ) -> Result<DialerHttpResponse, HttpError> {
        self.post_cctp_inner(raw_url, payload, &[], true)
    }

    fn post_cctp_inner(
        &self,
        raw_url: &str,
        payload: &str,
        extra_headers: &[(&str, &str)],
        use_fast_timeout: bool,
    ) -> Result<DialerHttpResponse, HttpError> {
        let resp = self
            .post_following_redirects_with_client(
                raw_url,
                payload,
                "application/x-www-form-urlencoded",
                true,
                extra_headers,
                constants::MAX_REDIRECTS,
                use_fast_timeout,
            )
            .map_err(HttpError::Message)?;
        if !(200..300).contains(&resp.status_code) {
            return Err(HttpError::Message(format!(
                "unexpected status: {}",
                resp.status_code
            )));
        }
        if resp.error_code == "200" {
            return Err(HttpError::DynamicZsmModule(resp));
        }
        Ok(resp)
    }

    pub fn post_following_redirects(
        &self,
        raw_url: &str,
        payload: &str,
        content_type: &str,
        include_common_cctp_headers: bool,
        extra_headers: &[(&str, &str)],
        max_redirects: usize,
    ) -> Result<DialerHttpResponse, String> {
        self.post_following_redirects_with_client(
            raw_url,
            payload,
            content_type,
            include_common_cctp_headers,
            extra_headers,
            max_redirects,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn post_following_redirects_with_client(
        &self,
        raw_url: &str,
        payload: &str,
        content_type: &str,
        include_common_cctp_headers: bool,
        extra_headers: &[(&str, &str)],
        max_redirects: usize,
        use_fast_timeout: bool,
    ) -> Result<DialerHttpResponse, String> {
        let client = if use_fast_timeout {
            &self.probe_client
        } else {
            &self.client
        };
        let mut current_url =
            Url::parse(raw_url).map_err(|e| format!("invalid URL '{raw_url}': {e}"))?;

        for hop in 0..=max_redirects {
            let mut req = client
                .post(current_url.clone())
                .header(CONTENT_TYPE, content_type)
                .body(payload.to_string());

            let mut algo_for_log = String::new();
            if include_common_cctp_headers {
                let (ua, cid, algo) = self.effective_cctp_headers();
                algo_for_log = algo.clone();
                req = req
                    .header(USER_AGENT, ua)
                    .header(ACCEPT, constants::REQUEST_ACCEPT)
                    .header("CDC-Checksum", md5_hex_lower(payload))
                    .header("Client-ID", sanitize_header_value(&cid))
                    .header("Algo-ID", sanitize_header_value(&algo));
            }
            for &(k, v) in extra_headers {
                if let (Ok(name), Ok(val)) = (
                    HeaderName::from_bytes(k.as_bytes()),
                    HeaderValue::from_str(v),
                ) {
                    req = req.header(name, val);
                }
            }
            if hop > 0 {
                req = self.apply_cdc_headers(req);
            }

            self.log_request_metadata("POST", &current_url, payload.as_bytes(), &algo_for_log);
            let resp = req
                .send()
                .map_err(|e| format!("HTTP POST {} failed: {e}", safe_url(&current_url)))?;
            let code = resp.status().as_u16();
            if (300..400).contains(&code) {
                self.update_redirect_headers(resp.headers());
                let location = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                if hop < max_redirects {
                    if let Some(loc) = location.filter(|s| !s.trim().is_empty()) {
                        current_url = current_url
                            .join(loc.trim())
                            .map_err(|e| format!("invalid redirect location '{loc}': {e}"))?;
                        continue;
                    }
                }
            }

            let final_url = resp.url().clone();
            let err_code = header_str(resp.headers(), "Error-Code");
            let sub_error = header_str(resp.headers(), "Sub-Error");
            let content_type = header_str(resp.headers(), "Content-Type");
            let body = read_limited_body(resp)?;
            self.log_response_metadata(&final_url, code, &err_code, &body);
            return Ok(DialerHttpResponse {
                body,
                final_url,
                status_code: code,
                content_type,
                error_code: err_code,
                sub_error,
            });
        }

        Err("redirect loop exceeded".into())
    }

    pub fn execute_get_raw(
        &self,
        raw_url: &str,
        headers: &[(&str, &str)],
    ) -> Result<DialerHttpResponse, String> {
        let url = Url::parse(raw_url).map_err(|e| format!("invalid URL '{raw_url}': {e}"))?;
        let mut req = self.client.get(url.clone());
        for &(k, v) in headers {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                req = req.header(name, val);
            }
        }
        let resp = req
            .send()
            .map_err(|e| format!("HTTP GET {} failed: {e}", safe_url(&url)))?;
        self.finish_response(resp)
    }

    pub fn execute_post_raw(
        &self,
        raw_url: &str,
        body: Vec<u8>,
        headers: &[(&str, &str)],
    ) -> Result<DialerHttpResponse, String> {
        let url = Url::parse(raw_url).map_err(|e| format!("invalid URL '{raw_url}': {e}"))?;
        let mut req = self.client.post(url.clone()).body(body);
        for &(k, v) in headers {
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                req = req.header(name, val);
            }
        }
        let resp = req
            .send()
            .map_err(|e| format!("HTTP POST {} failed: {e}", safe_url(&url)))?;
        self.finish_response(resp)
    }

    fn finish_response(&self, resp: Response) -> Result<DialerHttpResponse, String> {
        let code = resp.status().as_u16();
        let final_url = resp.url().clone();
        let err_code = header_str(resp.headers(), "Error-Code");
        let sub_error = header_str(resp.headers(), "Sub-Error");
        let content_type = header_str(resp.headers(), "Content-Type");
        let body = read_limited_body(resp)?;
        self.log_response_metadata(&final_url, code, &err_code, &body);
        Ok(DialerHttpResponse {
            body,
            final_url,
            status_code: code,
            content_type,
            error_code: err_code,
            sub_error,
        })
    }

    fn effective_ua_and_client_id(&self) -> (String, String) {
        let g = self.state.read().expect("state lock");
        let ua = if g.user_agent.trim().is_empty() {
            constants::DEFAULT_USER_AGENT.to_string()
        } else {
            g.user_agent.clone()
        };
        (ua, g.client_id.clone())
    }

    fn effective_cctp_headers(&self) -> (String, String, String) {
        let g = self.state.read().expect("state lock");
        let ua = if g.user_agent.trim().is_empty() {
            constants::DEFAULT_USER_AGENT.to_string()
        } else {
            g.user_agent.clone()
        };
        (ua, g.client_id.clone(), g.algo_id.clone())
    }

    fn update_redirect_headers(&self, headers: &HeaderMap) {
        let area = header_str(headers, "area");
        let school_id = header_str(headers, "schoolid");
        let domain = header_str(headers, "domain");
        if area.is_empty() && school_id.is_empty() && domain.is_empty() {
            return;
        }
        let mut g = self.state.write().expect("state lock");
        if !area.is_empty() {
            g.area = area;
        }
        if !school_id.is_empty() {
            g.school_id = school_id;
        }
        if !domain.is_empty() {
            g.domain = domain;
        }
    }

    fn apply_cdc_headers(&self, mut req: RequestBuilder) -> RequestBuilder {
        let g = self.state.read().expect("state lock");
        if !g.school_id.is_empty() {
            req = req.header("CDC-SchoolId", &g.school_id);
        }
        if !g.domain.is_empty() {
            req = req.header("CDC-Domain", &g.domain);
        }
        if !g.area.is_empty() {
            req = req.header("CDC-Area", &g.area);
        }
        req
    }

    fn log_request_metadata(&self, method: &str, url: &Url, bytes: &[u8], algo: &str) {
        let sha = sha256_hex_lower(bytes);
        let short_sha = &sha[..12.min(sha.len())];
        let via = self.local_ipv4.as_deref().unwrap_or("default");
        self.log_store.debug(format!(
            "HTTP {method} {} via={via} bytes={} sha={short_sha} algo={algo}",
            safe_url(url),
            bytes.len()
        ));
    }

    fn log_response_metadata(&self, url: &Url, status: u16, err_code: &str, data: &[u8]) {
        let sha = sha256_hex_lower(data);
        let short_sha = &sha[..12.min(sha.len())];
        self.log_store.debug(format!(
            "HTTP RESP {} status={status} errCode={err_code} bytes={} sha={short_sha}",
            safe_url(url),
            data.len()
        ));
    }
}

fn read_limited_body(resp: Response) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut limited = resp.take((constants::MAX_RESPONSE_BODY_BYTES + 1) as u64);
    limited
        .read_to_end(&mut out)
        .map_err(|e| format!("failed reading response body: {e}"))?;
    if out.len() > constants::MAX_RESPONSE_BODY_BYTES {
        return Err("response body exceeds 1 MiB limit".into());
    }
    Ok(out)
}

fn header_str(headers: &HeaderMap, name: &str) -> String {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn safe_url(url: &Url) -> String {
    let host = url.host_str().unwrap_or("");
    format!("{}://{}{}", url.scheme(), host, url.path())
}

fn sanitize_header_value(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|&ch| ch != '\r' && ch != '\n' && (ch as u32) >= 0x20 && (ch as u32) != 0x7F)
        .collect()
}
