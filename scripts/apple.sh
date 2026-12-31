#!/bin/bash
# What Apple's Developer Program gives, put where scripts/mac.sh looks for it (~/.config/datspin-pdf-apple, never in the repository). No Mac is needed.
#   apple.sh ask                      makes the key and request.csr. On developer.apple.com: Certificates > + > "Developer ID Application"
#                                     (G2 Sub-CA) > hand in request.csr > download the .cer
#   apple.sh cert FILE.cer            the certificate and the key in one: cert.p12
#   apple.sh notary ISSUER KEY FILE.p8   the key for notarizing: appstoreconnect.apple.com > Users and Access > Integrations > Team keys > +, role Developer
set -euo pipefail
Q=${DATSPIN_APPLE:-$HOME/.config/datspin-pdf-apple}; umask 077; mkdir -p "$Q"; export PATH="$(cd "$(dirname "$0")/.." && pwd)/work/tools/cargo/bin:$PATH"
case ${1:-} in
  ask) [ ! -f "$Q/key.pem" ] || { echo "$Q/key.pem is there already"; exit 1; }
    openssl req -new -newkey rsa:2048 -nodes -keyout "$Q/key.pem" -subj "/CN=Datspin PDF/C=JP" -out "$Q/request.csr" 2>/dev/null; echo "$Q/request.csr" ;;
  cert) openssl x509 -inform DER -in "$2" -out "$Q/cert.pem"
    [ "$(openssl x509 -in "$Q/cert.pem" -noout -pubkey)" = "$(openssl pkey -in "$Q/key.pem" -pubout)" ] || { echo "that certificate is not for the key made here"; exit 1; }
    openssl rand -hex 24 | tr -d '\n' > "$Q/cert.pass"
    # the older ciphers: what rcodesign reads
    openssl pkcs12 -export -legacy -inkey "$Q/key.pem" -in "$Q/cert.pem" -out "$Q/cert.p12" -passout "file:$Q/cert.pass"
    openssl x509 -in "$Q/cert.pem" -noout -subject -enddate ;;
  notary) rcodesign encode-app-store-connect-api-key -o "$Q/notary.json" "$2" "$3" "$4"; chmod 600 "$Q/notary.json"; echo "$Q/notary.json" ;;
  *) sed -n 2,8p "$0"; exit 1 ;;
esac
