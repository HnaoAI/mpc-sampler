#!/usr/bin/env bash
# Crée, une seule fois, le certificat auto-signé qui signe MPC Sampler à chaque version.
# Avec ce certificat, macOS garde l'autorisation « son du Mac » d'une mise à jour à l'autre.
#
# Usage : packaging/macos/creer-certificat.sh [dossier]   (Mac ou Linux, il faut openssl)
#
# Écrit dans le dossier (par défaut ./certificat-mpc-sampler) :
#   - mpc-sampler-signature.p12   le certificat et sa clé (à garder pour soi) ;
#   - MACOS_SIGN_P12.txt          ce même fichier en base64 → secret GitHub MACOS_SIGN_P12 ;
#   - MACOS_SIGN_PASSWORD.txt     son mot de passe            → secret GitHub MACOS_SIGN_PASSWORD.
# Les deux secrets se collent dans GitHub › Settings › Secrets and variables › Actions.
# Ne jamais mettre ces fichiers dans le dépôt : qui a la clé peut signer « au nom » de l'app.
set -euo pipefail

OUT="${1:-certificat-mpc-sampler}"
NAME="MPC Sampler"
mkdir -p "$OUT"
chmod 700 "$OUT"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

cat > "$TMP/cert.cnf" <<EOF
[req]
distinguished_name = dn
prompt = no
x509_extensions = ext
[dn]
CN = $NAME
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
EOF

# 20 ans : le certificat ne doit pas changer (sinon macOS redemande l'autorisation une fois).
openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -sha256 \
  -config "$TMP/cert.cnf" -keyout "$TMP/key.pem" -out "$TMP/cert.pem" 2>/dev/null

PASS=$(openssl rand -hex 16)
# Chiffrement « ancien » (3DES + SHA-1) : le seul que `security import` de macOS lit à coup sûr.
openssl pkcs12 -export -name "$NAME" -inkey "$TMP/key.pem" -in "$TMP/cert.pem" \
  -certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1 \
  -passout "pass:$PASS" -out "$OUT/mpc-sampler-signature.p12"

base64 < "$OUT/mpc-sampler-signature.p12" | tr -d '\n' > "$OUT/MACOS_SIGN_P12.txt"
printf '%s' "$PASS" > "$OUT/MACOS_SIGN_PASSWORD.txt"
chmod 600 "$OUT"/*

echo "Certificat « $NAME » créé dans $OUT :"
openssl x509 -in "$TMP/cert.pem" -noout -subject -enddate -fingerprint -sha1
echo "Colle MACOS_SIGN_P12.txt et MACOS_SIGN_PASSWORD.txt dans les secrets GitHub du même nom."
