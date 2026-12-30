"""生成 tests/qr_reference.txt：用 python-qrcode 为若干用例输出 8 种掩码下的矩阵。

用法：python scripts/qr_ref.py > tests/qr_reference.txt
依赖：pip install qrcode
"""

import qrcode

CASES = [
    ("123456789012345678", qrcode.constants.ERROR_CORRECT_L),
    ("HELLO WORLD", qrcode.constants.ERROR_CORRECT_Q),
    ("https://example.com/abc", qrcode.constants.ERROR_CORRECT_M),
    ("中文二维码测试", qrcode.constants.ERROR_CORRECT_H),
    ("A1-b2_C3", qrcode.constants.ERROR_CORRECT_M),
]

for content, ecc in CASES:
    for mask in range(8):
        q = qrcode.QRCode(error_correction=ecc, box_size=1, border=0)
        q.add_data(content)
        q.make(fit=True)
        q.makeImpl(False, mask)
        modules = q.modules
        print("CASE", content, "mask", mask, "ver", q.version, "size", len(modules))
        for row in modules:
            print("".join("1" if v else "0" for v in row))
