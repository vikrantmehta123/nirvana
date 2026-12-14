//! Expand compiler metadata only. Identifiers, paths, literal values and type
//! strings are source or compiler data and must survive verbatim.
use crate::Node;

pub(crate) fn kind(name: &str) -> &str {
    match name {
        "Pat" => "Pattern",
        "PatField" => "Pattern field",
        "PatExpr" => "Pattern expression",
        "Ty" => "Type",
        "TyPat" => "Type pattern",
        "TyAlias" => "Type alias",
        "Expr" => "Expression",
        "Stmt" => "Statement",
        "Fn" => "Function",
        "FnDecl" => "Function declaration",
        "FnPtr" => "Function pointer",
        "BareFn" => "Bare function",
        "AssocFn" => "Associated function",
        "AssocTy" => "Associated type",
        "AssocConst" => "Associated constant",
        "Const" => "Constant",
        "AnonConst" => "Anonymous constant",
        "Param" => "Parameter",
        "GenericParam" => "Generic parameter",
        "Ident" => "Identifier",
        "Ref" => "Reference",
        "VarRef" => "Variable reference",
        "UpvarRef" => "Captured variable reference",
        "Deref" => "Dereference",
        "AddrOf" => "Address of",
        "MacCall" => "Macro call",
        "MacDef" => "Macro definition",
        "Lit" => "Literal",
        "Str" => "String",
        "Int" => "Integer",
        "Bool" => "Boolean",
        "ByteStr" => "Byte string",
        "ZstLiteral" => "Zero-sized type literal",
        "Tup" => "Tuple",
        "Ret" => "Return",
        "Semi" => "Semicolon",
        "Init" => "Initializer",
        "Impl" => "Implementation",
        "ImplItem" => "Implementation item",
        "FieldDef" => "Field definition",
        "ExprField" => "Expression field",
        "QPath" => "Qualified path",
        "AssignOp" => "Assignment operator",
        "BinaryOp" => "Binary operator",
        "UnaryOp" => "Unary operator",
        "Adt" => "Algebraic data type",
        "Ctor" => "Constructor",
        "InlineAsm" => "Inline assembly",
        "ExternCrate" => "External crate",
        "ImplTrait" => "Implementation of trait",
        "LangItem" => "Language item",
        "Ptr" => "Pointer",
        "Infer" => "Inferred",
        "Err" => "Error",
        _ => name,
    }
}

impl Node {
    pub fn expand_labels(&mut self) {
        let owner = self
            .owner
            .strip_prefix(" [")
            .and_then(|s| s.strip_suffix(']'));
        if let Some(s) = owner {
            self.owner = format!(" [{}]", kind(s));
        }
        // A bare leaf without an owner may itself be a user-supplied name.
        if !self.owner.is_empty() || !self.children.is_empty() {
            let (tag, tail) = self.label.split_once(' ').unwrap_or((&self.label, ""));
            let full = kind(tag);
            if full != tag {
                self.label = if tail.is_empty() {
                    full.into()
                } else {
                    format!("{full} {tail}")
                };
            }
        }
        for child in &mut self.children {
            child.expand_labels()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_user_names_and_complete_types() {
        let mut n = Node {
            offset: 0,
            label: "Ident Pat".into(),
            owner: " [Pat]".into(),
            children: vec![Node {
                offset: 0,
                label: "Path Ty".into(),
                owner: " : std::option::Option<&'{erased} str>".into(),
                children: vec![],
            }],
        };
        n.expand_labels();
        assert_eq!(n.label, "Identifier Pat");
        assert_eq!(n.owner, " [Pattern]");
        assert_eq!(n.children[0].label, "Path Ty");
        assert_eq!(
            n.children[0].owner,
            " : std::option::Option<&'{erased} str>"
        );
    }
}
