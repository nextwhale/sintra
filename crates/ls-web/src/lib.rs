pub const INDEX: &str = include_str!("../assets/index.html");

#[cfg(test)]
mod tests {
    #[test]
    fn index_is_html() {
        assert!(super::INDEX.trim_start().starts_with("<!doctype html>"));
    }
}
