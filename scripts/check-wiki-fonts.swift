import Foundation
import CoreText
for style in ["Regular","Bold","Thin"] {
    let url = URL(fileURLWithPath:"Brand/fonts/SemaWiki-\(style).ttf")
    precondition(CTFontManagerRegisterFontsForURL(url as CFURL,.process,nil))
}
func face(_ name:String) -> CTFont {
    let f = CTFontCreateWithName("SemaWiki-\(name)" as CFString,17,nil)
    precondition(CTFontCopyFamilyName(f) as String == "Sema Wiki")
    return f
}
let key=NSAttributedString.Key(kCTFontAttributeName as String)
let normal=face("Regular"), thin=face("Thin")
let text="До **пятницы** и [[Встреча]] 🧑‍💻"
let source=NSMutableAttributedString(string:text,attributes:[key:normal])
let hidden=CharacterSet(charactersIn:"*[]")
let visible=String(text.unicodeScalars.filter{!hidden.contains($0)})
for i in 0..<source.length {
    if let u=UnicodeScalar((text as NSString).character(at:i)),hidden.contains(u) {
        source.addAttribute(key,value:thin,range:NSRange(location:i,length:1))
    }
}
let plain=NSAttributedString(string:visible,attributes:[key:normal])
let a=CTLineCreateWithAttributedString(source), b=CTLineCreateWithAttributedString(plain)
var j=0
for i in 0...source.length {
    let delta=abs(CTLineGetOffsetForStringIndex(a,i,nil)-CTLineGetOffsetForStringIndex(b,j,nil))
    precondition(delta<0.05,"Caret mismatch at \(i): \(delta)")
    if i<source.length && (source.attribute(key,at:i,effectiveRange:nil) as! CTFont) == normal {j+=1}
}
print("Verified",source.length+1,"caret positions")
let richTypesetter=CTTypesetterCreateWithAttributedString(source)
let plainTypesetter=CTTypesetterCreateWithAttributedString(plain)
for width in stride(from:70.0,through:310.0,by:5.0) {
    var m=0, n=0
    while n<plain.length {
        let r=CTTypesetterSuggestLineBreak(richTypesetter,m,width)
        let s=CTTypesetterSuggestLineBreak(plainTypesetter,n,width)
        precondition(r>0 && s>0)
        let actual=(text as NSString).substring(with:NSRange(location:m,length:r)).components(separatedBy:hidden).joined()
        let expected=(visible as NSString).substring(with:NSRange(location:n,length:s))
        precondition(actual==expected,"Wrap mismatch at \(width): \(actual) / \(expected)")
        m+=r;n+=s
    }
}
print("Verified wraps at 49 widths")
