//! Chiffrement des secrets sur le bus, `dh-ietf1024-sha256-aes128-cbc-pkcs7` :
//! échange Diffie-Hellman sur le groupe 2 d'Oakley (RFC 2409 §6.2,
//! générateur 2), secret partagé complété à 128 octets, clé AES-128 tirée par
//! HKDF-SHA256 (ni sel ni info), puis AES-128-CBC/PKCS#7 avec un vecteur
//! aléatoire par secret. C'est l'algorithme de libsecret.
//!
//! Il écarte les secrets des journaux du bus (`dbus-monitor`) ; le groupe de
//! 1024 bits est imposé par la spécification. `num-bigint` n'efface pas ses
//! calculs intermédiaires : seuls la clé privée d'origine, le secret partagé
//! et la clé AES le sont.

use aes::Aes128;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
use num_bigint::BigUint;
use zeroize::Zeroizing;

pub const ALGORITHM: &str = "dh-ietf1024-sha256-aes128-cbc-pkcs7";

/// Taille du premier, et de la clé privée.
const GROUP_LEN: usize = 128;

/// Premier du groupe 2 (RFC 2409 §6.2).
const PRIME: &[u8] = b"FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD1\
29024E088A67CC74020BBEA63B139B22514A08798E3404DD\
EF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245\
E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED\
EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE65381\
FFFFFFFFFFFFFFFF";

fn prime() -> BigUint {
    BigUint::parse_bytes(PRIME, 16).expect("premier de la RFC 2409")
}

fn random<const N: usize>() -> Result<Zeroizing<[u8; N]>, String> {
    let mut bytes = Zeroizing::new([0; N]);
    getrandom::fill(bytes.as_mut()).map_err(|e| format!("hasard indisponible : {e}"))?;
    Ok(bytes)
}

/// Notre moitié de l'échange.
pub struct KeyPair {
    private: Zeroizing<[u8; GROUP_LEN]>,
    pub public: Vec<u8>,
}

impl KeyPair {
    pub fn generate() -> Result<Self, String> {
        let private = random()?;
        let public = BigUint::from(2u32)
            .modpow(&BigUint::from_bytes_be(private.as_ref()), &prime())
            .to_bytes_be();
        Ok(Self { private, public })
    }

    /// Clé de la session, d'après la clé publique de l'autre côté.
    pub fn agree(&self, peer: &[u8]) -> Result<Key, String> {
        let prime = prime();
        let peer = BigUint::from_bytes_be(peer);
        // Clés dégénérées (0, 1, p−1, ≥ p) : le secret partagé serait connu.
        if peer <= BigUint::from(1u32) || peer >= &prime - 1u32 {
            return Err("clé publique du service invalide".into());
        }
        let shared = Zeroizing::new(
            peer.modpow(&BigUint::from_bytes_be(self.private.as_ref()), &prime)
                .to_bytes_be(),
        );
        Ok(Key::derive(&shared))
    }
}

/// Clé AES de la session.
pub struct Key(Zeroizing<[u8; 16]>);

impl Key {
    fn derive(shared: &[u8]) -> Self {
        let mut padded = Zeroizing::new([0; GROUP_LEN]);
        padded[GROUP_LEN - shared.len()..].copy_from_slice(shared);
        let mut key = Zeroizing::new([0; 16]);
        hkdf::Hkdf::<sha2::Sha256>::new(None, padded.as_ref())
            .expand(&[], key.as_mut())
            .expect("16 octets tiennent dans HKDF-SHA256");
        Self(key)
    }

    /// (vecteur d'initialisation, secret chiffré).
    pub fn encrypt(&self, secret: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
        let iv = random::<16>()?;
        let sealed = cbc::Encryptor::<Aes128>::new((&*self.0).into(), (&*iv).into())
            .encrypt_padded_vec::<Pkcs7>(secret);
        Ok((iv.to_vec(), sealed))
    }

    pub fn decrypt(&self, iv: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
        let unreadable = || "secret illisible".to_owned();
        let iv: &[u8; 16] = iv.try_into().map_err(|_| unreadable())?;
        cbc::Decryptor::<Aes128>::new((&*self.0).into(), iv.into())
            .decrypt_padded_vec::<Pkcs7>(sealed)
            .map(Zeroizing::new)
            .map_err(|_| unreadable())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echange_et_aller_retour() {
        let (us, them) = (KeyPair::generate().unwrap(), KeyPair::generate().unwrap());
        let (ours, theirs) = (
            us.agree(&them.public).unwrap(),
            them.agree(&us.public).unwrap(),
        );
        for secret in [
            "",
            "mot de passe",
            "exactement 16 o.",
            "é".repeat(200).as_str(),
        ] {
            let (iv, sealed) = ours.encrypt(secret.as_bytes()).unwrap();
            assert_ne!(sealed, secret.as_bytes());
            assert_eq!(&**theirs.decrypt(&iv, &sealed).unwrap(), secret.as_bytes());
        }
        // Un vecteur neuf à chaque secret.
        assert_ne!(ours.encrypt(b"x").unwrap(), ours.encrypt(b"x").unwrap());
    }

    #[test]
    fn cles_degenerees_et_donnees_abimees() {
        let us = KeyPair::generate().unwrap();
        for peer in [
            vec![],
            vec![1],
            (prime() - 1u32).to_bytes_be(),
            prime().to_bytes_be(),
        ] {
            assert!(us.agree(&peer).is_err());
        }
        let key = us.agree(&KeyPair::generate().unwrap().public).unwrap();
        let (iv, sealed) = key.encrypt(b"secret").unwrap();
        assert!(key.decrypt(&iv[..8], &sealed).is_err());
        assert!(key.decrypt(&iv, &sealed[..5]).is_err());
        assert!(key.decrypt(&iv, &[]).is_err());
    }

    /// Un secret partagé court est complété à gauche : la clé ne dépend que
    /// de sa valeur.
    #[test]
    fn secret_partage_complete() {
        let mut long = [0; GROUP_LEN];
        long[GROUP_LEN - 2..].copy_from_slice(&[4, 2]);
        assert_eq!(*Key::derive(&[4, 2]).0, *Key::derive(&long).0);
    }
}
