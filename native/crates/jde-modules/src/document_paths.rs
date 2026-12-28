/// Shared by the project broker and the Explorer open gesture. The file
/// descriptor and size are always checked separately before reading.
pub fn is_document_path(path: &str) -> bool {
    path.len() <= 4096
        && document(path.rsplit('/').next().unwrap_or_default())
        && path.split('/').all(allowed)
}

pub(crate) fn document(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, suffix)| {
        !stem.is_empty()
            && ["pdf", "doc", "docx", "odt"]
                .iter()
                .any(|ext| suffix.eq_ignore_ascii_case(ext))
    })
}

pub(crate) fn allowed(name: &str) -> bool {
    if name.len() > 255 || name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    !matches!(
        lower.as_str(),
        "" | "."
            | ".."
            | ".git"
            | ".ssh"
            | ".gnupg"
            | ".aws"
            | ".kube"
            | ".netrc"
            | ".npmrc"
            | ".pypirc"
            | ".env"
            | "id_rsa"
            | "id_dsa"
            | "id_ecdsa"
            | "id_ed25519"
    ) && !lower.starts_with(".env.")
        && !lower.starts_with(".jde-module-")
        && !lower.ends_with(".pem")
        && !lower.ends_with(".key")
}
