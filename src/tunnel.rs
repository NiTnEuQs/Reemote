//! Tunnel de connexion à distance (iroh) : seul module qui touche à tokio.
//! Squelette pour valider la compilation sur toutes les plateformes.

/// Identifiant public (affichable) correspondant à une clé secrète d'hôte.
pub fn id_from_secret(secret: [u8; 32]) -> String {
    iroh::SecretKey::from_bytes(&secret).public().to_string()
}
