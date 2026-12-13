#!/usr/bin/env python3
"""Regenerates the certificate fixtures in tests/x509/data with Python's
`cryptography` package, an implementation independent of Kei. The fixtures
are committed; CI does not run this script."""
import datetime
import os
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, ed25519, padding, rsa
from cryptography.x509.oid import NameOID, ExtendedKeyUsageOID

out = os.path.join(os.path.dirname(__file__), "data")
t0 = datetime.datetime(2025, 1, 1, tzinfo=datetime.timezone.utc)
t1 = datetime.datetime(2035, 1, 1, tzinfo=datetime.timezone.utc)


def name(cn):
    return x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, cn)])


def cert(subject, key, issuer, issuer_key, ca, hash_alg, pss=False, sans=None, path_len=None, extra=()):
    b = (x509.CertificateBuilder().subject_name(name(subject)).issuer_name(name(issuer))
         .public_key(key.public_key()).serial_number(x509.random_serial_number())
         .not_valid_before(t0).not_valid_after(t1)
         .add_extension(x509.BasicConstraints(ca=ca, path_length=path_len if ca else None), critical=True))
    if ca:
        b = b.add_extension(x509.KeyUsage(False, False, False, False, False, True, True, False, False), critical=True)
    else:
        b = b.add_extension(x509.KeyUsage(True, False, False, False, False, False, False, False, False), critical=True)
        b = b.add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), critical=False)
    if sans:
        b = b.add_extension(x509.SubjectAlternativeName([x509.DNSName(s) for s in sans]), critical=False)
    for ext, crit in extra:
        b = b.add_extension(ext, critical=crit)
    kw = {}
    if pss:
        kw["rsa_padding"] = padding.PSS(padding.MGF1(hash_alg), hash_alg.digest_size)
    return b.sign(issuer_key, hash_alg, **kw)


def pem(*certs):
    return b"".join(c.public_bytes(serialization.Encoding.PEM) for c in certs)


def write(fname, data):
    with open(os.path.join(out, fname), "wb") as f:
        f.write(data)


rsa_root = rsa.generate_private_key(65537, 2048)
p256_int = ec.generate_private_key(ec.SECP256R1())
ed_leaf = ed25519.Ed25519PrivateKey.generate()
root = cert("Kei Test Root", rsa_root, "Kei Test Root", rsa_root, True, hashes.SHA256())
inter = cert("Kei Test P-256", p256_int, "Kei Test Root", rsa_root, True, hashes.SHA384(), path_len=0)
leaf = cert("leaf", ed_leaf, "Kei Test P-256", p256_int, False, hashes.SHA256(), sans=["example.com", "*.example.com"])
write("chain-ecdsa.pem", pem(leaf, inter, root))

rsa_int = rsa.generate_private_key(65537, 3072)
p256_leaf = ec.generate_private_key(ec.SECP256R1())
inter2 = cert("Kei Test PSS", rsa_int, "Kei Test Root", rsa_root, True, hashes.SHA256(), pss=True)
leaf2 = cert("leaf2", p256_leaf, "Kei Test PSS", rsa_int, False, hashes.SHA512(), pss=True, sans=["www.kei.test"])
write("chain-pss.pem", pem(leaf2, inter2, root))

ed_root = ed25519.Ed25519PrivateKey.generate()
eroot = cert("Kei Ed Root", ed_root, "Kei Ed Root", ed_root, True, None)
leaf3 = cert("leaf3", rsa_int, "Kei Ed Root", ed_root, False, None, sans=["a.kei.test"])
write("chain-ed25519.pem", pem(leaf3, eroot))

# An unknown critical extension: parsing must refuse it.
unk = x509.UnrecognizedExtension(x509.ObjectIdentifier("1.3.6.1.4.1.99999.1"), b"\x05\x00")
write("critical-unknown.pem", pem(cert("crit", p256_leaf, "Kei Test P-256", p256_int, False, hashes.SHA256(), extra=[(unk, True)])))
write("noncritical-unknown.pem", pem(cert("ok", p256_leaf, "Kei Test P-256", p256_int, False, hashes.SHA256(), extra=[(unk, False)])))

# Byte surgery on a valid certificate: a changed byte in the signed part
# (parses, signature fails), a trailing byte, and a non-minimal length.
der = bytearray(leaf.public_bytes(serialization.Encoding.DER))
i = der.find(b"leaf")
der[i] ^= 1
tampered = x509.load_der_x509_certificate(bytes(der))
write("tampered.pem", pem(tampered, inter))
good = leaf.public_bytes(serialization.Encoding.DER)


def pem_der(d):
    import base64
    b = base64.encodebytes(d).decode().replace("\n", "")
    lines = [b[i:i + 64] for i in range(0, len(b), 64)]
    return ("-----BEGIN CERTIFICATE-----\n" + "\n".join(lines) + "\n-----END CERTIFICATE-----\n").encode()


assert good[1] == 0x82
long_form = good[:1] + b"\x83\x00" + good[2:]
write("malformed.pem", pem_der(good + b"\x00") + pem_der(long_form) + pem_der(good[:-1]))

# Chain rules: a second CA under the path-length-0 intermediate, a leaf
# issued by a non-CA, and a leaf only for TLS clients.
p256_b = ec.generate_private_key(ec.SECP256R1())
int_b = cert("Kei Test Sub", p256_b, "Kei Test P-256", p256_int, True, hashes.SHA256())
leaf_b = cert("leafb", p256_leaf, "Kei Test Sub", p256_b, False, hashes.SHA256(), sans=["deep.kei.test"])
write("pathlen.pem", pem(leaf_b, int_b, inter, root))
leaf_c = cert("leafc", p256_leaf, "leaf", ed_leaf, False, None, sans=["c.kei.test"])
write("non-ca-issuer.pem", pem(leaf_c, leaf, inter, root))
client = (x509.CertificateBuilder().subject_name(name("client")).issuer_name(name("Kei Test P-256"))
          .public_key(p256_leaf.public_key()).serial_number(x509.random_serial_number())
          .not_valid_before(t0).not_valid_after(t1)
          .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.CLIENT_AUTH]), critical=False)
          .add_extension(x509.SubjectAlternativeName([x509.DNSName("client.kei.test")]), critical=False)
          .sign(p256_int, hashes.SHA256()))
write("client-only.pem", pem(client, inter, root))
