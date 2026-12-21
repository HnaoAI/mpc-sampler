#!/usr/bin/env bash
# Signe « MPC Sampler.app ». Usage : packaging/macos/signer.sh "chemin/MPC Sampler.app"
#
# macOS retient les autorisations (son du Mac, micro) d'après l'identité de signature de l'app.
# Une signature « ad hoc » change à chaque version : macOS oublie alors l'autorisation après
# chaque mise à jour et la redemande. Avec un certificat fixe (même auto-signé), l'exigence
# retenue par macOS (« identifier … and certificate root = H"…" ») reste la même d'une version
# à l'autre, et l'autorisation donnée une fois est gardée.
#
# D'où vient le certificat :
#   - CI : secrets MACOS_SIGN_P12 (fichier .p12 en base64) et MACOS_SIGN_PASSWORD,
#     créés une seule fois avec packaging/macos/creer-certificat.sh ;
#   - Mac local : MACOS_SIGN_IDENTITY="MPC Sampler" si le certificat est dans le trousseau ;
#   - sinon : signature ad hoc (l'app se lance, mais l'autorisation sera redemandée).
set -euo pipefail

APP="$1"
BUNDLE_ID=io.github.hnaoai.mpc-sampler
IDENTITY="${MACOS_SIGN_IDENTITY:-}"
KEYCHAIN=""

if [ -n "${MACOS_SIGN_P12:-}" ]; then
  TMP=$(mktemp -d)
  KEYCHAIN="$TMP/signature.keychain-db"
  KC_PASS=$(uuidgen)
  OLD_LIST=$(security list-keychains -d user | tr -d '"')
  cleanup() {
    # shellcheck disable=SC2086
    security list-keychains -d user -s $OLD_LIST || true
    security delete-keychain "$KEYCHAIN" 2>/dev/null || true
    rm -rf "$TMP"
  }
  trap cleanup EXIT

  security create-keychain -p "$KC_PASS" "$KEYCHAIN"
  security set-keychain-settings -lut 3600 "$KEYCHAIN"
  security unlock-keychain -p "$KC_PASS" "$KEYCHAIN"
  printf '%s' "$MACOS_SIGN_P12" | base64 --decode > "$TMP/signature.p12"
  security import "$TMP/signature.p12" -k "$KEYCHAIN" -f pkcs12 \
    -P "${MACOS_SIGN_PASSWORD:-}" -T /usr/bin/codesign >/dev/null
  rm -f "$TMP/signature.p12"
  # Laisse codesign utiliser la clé sans fenêtre de confirmation.
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KC_PASS" "$KEYCHAIN" >/dev/null
  # Le trousseau temporaire en tête de la liste de recherche.
  # shellcheck disable=SC2086
  security list-keychains -d user -s "$KEYCHAIN" $OLD_LIST

  # Empreinte SHA-1 du certificat. Il est auto-signé, donc pas « valide » pour
  # find-identity -v : on prend la première identité trouvée, valide ou non.
  IDENTITY=$(security find-identity -p codesigning "$KEYCHAIN" | awk '/^ *[0-9]+\)/ {print $2; exit}')
  if [ -z "$IDENTITY" ]; then
    IDENTITY=$(security find-certificate -a -Z "$KEYCHAIN" | awk '/SHA-1/ {print $NF; exit}')
  fi
  [ -n "$IDENTITY" ] || { echo "Aucun certificat dans MACOS_SIGN_P12" >&2; exit 1; }
fi

if [ -n "$IDENTITY" ]; then
  echo "Signature avec le certificat : $IDENTITY"
  SIGN_ARGS=(--force --sign "$IDENTITY" --identifier "$BUNDLE_ID")
  if [ -n "$KEYCHAIN" ]; then SIGN_ARGS+=(--keychain "$KEYCHAIN"); fi
else
  echo "::warning::Signature ad hoc : macOS redemandera l'autorisation du son du Mac après chaque mise à jour (voir packaging/macos/creer-certificat.sh)."
  SIGN_ARGS=(--force --sign - --identifier "$BUNDLE_ID")
fi

# Le programme d'abord, puis le paquet (une signature est obligatoire sur Apple Silicon).
codesign "${SIGN_ARGS[@]}" "$APP/Contents/MacOS/mpc-sampler"
codesign "${SIGN_ARGS[@]}" "$APP"
codesign --verify --strict --verbose=1 "$APP"
echo "Exigence retenue par macOS pour les autorisations :"
codesign -d -r- "$APP" 2>&1 | grep designated || true
