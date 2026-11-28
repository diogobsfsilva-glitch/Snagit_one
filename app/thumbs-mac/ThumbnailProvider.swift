// Miniaturas dos documentos `.rcx` no Finder (LIB-08), macOS: extensão de Quick Look.
//
// O `.rcx` é um ZIP com a entrada `thumbnail.png` guardada sem compressão (ver `document.rs`): lê-se o
// diretório central, encontra-se a entrada e desenha-se a imagem ajustada ao tamanho pedido. Corre na
// sandbox do sistema; um ficheiro malformado dá só «sem miniatura».

import CoreGraphics
import Foundation
import ImageIO
import QuickLookThumbnailing

final class ThumbnailProvider: QLThumbnailProvider {
    override func provideThumbnail(for request: QLFileThumbnailRequest, _ handler: @escaping (QLThumbnailReply?, Error?) -> Void) {
        guard let data = try? Data(contentsOf: request.fileURL, options: .alwaysMapped),
              let png = storedEntry(named: "thumbnail.png", in: data),
              let source = CGImageSourceCreateWithData(png as CFData, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
              image.width > 0, image.height > 0
        else {
            handler(nil, NSError(domain: "pt.recorte.miniaturas", code: 1))
            return
        }
        let (w, h) = (CGFloat(image.width), CGFloat(image.height))
        let k = min(request.maximumSize.width / w, request.maximumSize.height / h)
        let size = CGSize(width: max(1, (w * k).rounded()), height: max(1, (h * k).rounded()))
        handler(QLThumbnailReply(contextSize: size) { context in
            context.interpolationQuality = .high
            context.draw(image, in: CGRect(origin: .zero, size: size))
            return true
        }, nil)
    }
}

/// Entrada guardada sem compressão (método 0) num ZIP, pelo diretório central. `nil` se não existir,
/// estiver comprimida, passar de 20 MB ou o ficheiro estiver cortado.
func storedEntry(named name: String, in zip: Data) -> Data? {
    let bytes = [UInt8](zip)
    func u16(_ i: Int) -> Int? { i + 2 <= bytes.count ? Int(bytes[i]) | Int(bytes[i + 1]) << 8 : nil }
    func u32(_ i: Int) -> Int? {
        guard let lo = u16(i), let hi = u16(i + 2) else { return nil }
        return lo | hi << 16
    }
    // Fim do diretório central: nos últimos 64 KiB + 22 bytes (comentário máximo).
    var end = -1
    var i = bytes.count - 22
    while i >= max(0, bytes.count - 65_557) {
        if u32(i) == 0x0605_4B50 { end = i; break }
        i -= 1
    }
    guard end >= 0, let count = u16(end + 10), var p = u32(end + 16) else { return nil }
    let wanted = [UInt8](name.utf8)
    for _ in 0..<count {
        guard u32(p) == 0x0201_4B50, let method = u16(p + 10), let size = u32(p + 20),
              let nameLen = u16(p + 28), let extraLen = u16(p + 30), let commentLen = u16(p + 32),
              let local = u32(p + 42), p + 46 + nameLen <= bytes.count
        else { return nil }
        if Array(bytes[(p + 46)..<(p + 46 + nameLen)]) == wanted {
            guard method == 0, size <= 20 * 1024 * 1024, u32(local) == 0x0403_4B50,
                  let ln = u16(local + 26), let le = u16(local + 28)
            else { return nil }
            let start = local + 30 + ln + le
            guard start + size <= bytes.count else { return nil }
            return Data(bytes[start..<(start + size)])
        }
        p += 46 + nameLen + extraLen + commentLen
    }
    return nil
}
