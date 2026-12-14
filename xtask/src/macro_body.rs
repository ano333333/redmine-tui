//! マクロの本体を式の並びとして読む。

use syn::Expr;
use syn::Token;
use syn::parse::ParseStream;

/// `,`か`;`で区切った式の並び。`vec![x; n]`も含む。
pub(crate) fn macro_exprs(input: ParseStream) -> syn::Result<Vec<Expr>> {
    let mut exprs = Vec::new();
    while !input.is_empty() {
        exprs.push(input.parse()?);
        if input.is_empty() {
            break;
        }
        let lookahead = input.lookahead1();
        if lookahead.peek(Token![,]) {
            input.parse::<Token![,]>()?;
        } else if lookahead.peek(Token![;]) {
            input.parse::<Token![;]>()?;
        } else {
            return Err(lookahead.error());
        }
    }
    Ok(exprs)
}
