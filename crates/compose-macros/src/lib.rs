//! compose-rs L2 宏层：为 `@Composable` 函数注入隐藏参数，并在调用点穿线。
//!
//! - `#[composable]`：保留原函数签名，另生成同名类型的 `__compose_call` 关联函数。
//! - `compose_call!(foo, args..)`：通过同名类型调用关联函数并传 Composer / Changed。
//! - `Compose! { .. }`：块内 PascalCase 调用自动改写为 `compose_call!`。

use proc_macro::TokenStream;
use proc_macro2::{Ident, Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::punctuated::Punctuated;
use syn::visit_mut::{self, VisitMut};
use syn::parse::{Parse, ParseStream};
use syn::{
    parse_macro_input, parse_quote, Block, Expr, FnArg, ItemFn, Pat, Path, Token,
};

/// `Compose! { .. }` 的输入：可选显式白名单 + 代码块。
struct ComposeInput {
    allow: Option<Vec<Ident>>,
    body: Block,
}

impl Parse for ComposeInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.peek(syn::token::Bracket) {
            let content;
            syn::bracketed!(content in input);
            let allow = Punctuated::<Ident, Token![,]>::parse_terminated(&content)?
                .into_iter()
                .collect();
            input.parse::<Token![,]>()?;
            let tokens: TokenStream2 = input.parse()?;
            let body: Block = parse_quote!({ #tokens });
            Ok(Self {
                allow: Some(allow),
                body,
            })
        } else {
            let tokens: TokenStream2 = input.parse()?;
            let body: Block = parse_quote!({ #tokens });
            Ok(Self {
                allow: None,
                body,
            })
        }
    }
}

/// 把具名调用路径改写成同名类型的 `__compose_call` 关联函数路径。
fn compose_call_path(callee: &Expr) -> Option<Path> {
    let Expr::Path(expr_path) = callee else { return None };
    if expr_path.qself.is_some() {
        return None;
    }
    let mut path = expr_path.path.clone();
    path.segments.push(parse_quote!(__compose_call));
    Some(path)
}

/// 路径与字面量实参可绑定到局部快照而不破坏 unsize coercion；其余类型保持原位展开。
fn is_simple_arg(expr: &Expr) -> bool {
    matches!(expr, Expr::Path(_) | Expr::Lit(_))
}

fn call_arg_idents(func: &ItemFn) -> syn::Result<Vec<Ident>> {
    let mut idents = Vec::new();
    for input in &func.sig.inputs {
        match input {
            FnArg::Typed(arg) => {
                if let Pat::Ident(pat) = &*arg.pat {
                    idents.push(pat.ident.clone());
                } else {
                    return Err(syn::Error::new_spanned(
                        &arg.pat,
                        "#[composable] 暂只支持简单标识符参数",
                    ));
                }
            }
            FnArg::Receiver(recv) => {
                return Err(syn::Error::new_spanned(
                    recv,
                    "#[composable] 不支持方法接收者",
                ));
            }
        }
    }
    Ok(idents)
}

/// 标记一个 composable 函数。
///
/// 原函数签名保持不变；同名类型上的 `__compose_call` 接收 Composer / Changed 与原参数。
#[proc_macro_attribute]
pub fn composable(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let func = parse_macro_input!(item as ItemFn);

    if func.sig.asyncness.is_some()
        || matches!(func.sig.safety, syn::Safety::Unsafe(_))
        || func.sig.constness.is_some()
    {
        return syn::Error::new_spanned(
            &func.sig,
            "#[composable] 暂不支持 async / unsafe / const fn",
        )
        .to_compile_error()
        .into();
    }

    let arg_idents = match call_arg_idents(&func) {
        Ok(v) => v,
        Err(e) => return e.to_compile_error().into(),
    };

    let composer = Ident::new("__compose_composer", Span::call_site());
    let changed = Ident::new("__compose_changed", Span::call_site());
    let type_name = func.sig.ident.clone();
    let struct_name = format_ident!("__ComposeType_{}", type_name);

    let mut impl_sig = func.sig.clone();
    impl_sig.ident = parse_quote!(__compose_call);
    impl_sig.inputs.insert(0, parse_quote!(#changed: ::compose::runtime::Changed));
    impl_sig.inputs.insert(0, parse_quote!(#composer: ::compose::runtime::Composer));

    let attrs = &func.attrs;
    let vis = &func.vis;
    let orig_sig = &func.sig;
    let original_body = &func.block;
    let guard = Ident::new(
        &format!("__compose_guard_{}", type_name),
        Span::call_site(),
    );
    let restart = Ident::new(
        &format!("__compose_restart_{}", type_name),
        Span::call_site(),
    );
    // 只有返回 () 的 composable 才能安全地用 if 块包裹函数体做跳过。
    let returns_unit = match &func.sig.output {
        syn::ReturnType::Default => true,
        syn::ReturnType::Type(_, ty) => {
            matches!(&**ty, syn::Type::Tuple(tuple) if tuple.elems.is_empty())
        }
    };
    let impl_body = if returns_unit {
        quote! {
            let #guard = ::compose::runtime::enter_composer(#composer);
            let #restart = ::compose::runtime::start_restart_group(
                #composer.call_site(), #changed,
            );
            if ::compose::runtime::restart_group_should_execute(&#restart) {
                #original_body
            }
        }
    } else {
        quote! {
            let #guard = ::compose::runtime::enter_composer(#composer);
            #original_body
        }
    };

    quote! {
        #[doc(hidden)]
        #[allow(non_camel_case_types)]
        #vis struct #struct_name;

        #[doc(hidden)]
        #[allow(non_camel_case_types)]
        #vis type #type_name = #struct_name;

        #[doc(hidden)]
        impl #type_name {
            #vis #impl_sig { #impl_body }
        }

        #(#attrs)*
        #vis #orig_sig {
            #type_name::__compose_call(
                ::compose::runtime::current_composer(),
                ::compose::runtime::Changed::UNKNOWN,
                #(#arg_idents),*
            )
        }
    }
    .into()
}

/// 在调用点传隐藏参数：`compose_call!(Foo, arg1, arg2)`。
#[proc_macro]
pub fn compose_call(input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(input with Punctuated::<Expr, Token![,]>::parse_terminated);
    let mut iter = args.into_iter();
    let Some(callee) = iter.next() else {
        return syn::Error::new(Span::call_site(), "compose_call! 缺少被调用函数")
            .to_compile_error()
            .into();
    };
    let Some(callee_path) = compose_call_path(&callee) else {
        return syn::Error::new_spanned(
            &callee,
            "compose_call! 需要具名函数路径（#[composable] 生成同名类型）",
        )
        .to_compile_error()
        .into();
    };
    let call_args: Vec<Expr> = iter.collect();
    let site = Ident::new("__compose_site", Span::call_site());
    let changed = Ident::new("__compose_changed", Span::call_site());

    // 简单实参（路径/字面量）绑定一次：既参与 changed 比较又传给调用，不重复求值。
    // 复杂表达式（闭包、块等）保持原位展开，保留 unsize coercion 与单次求值语义，
    // 对应 changed 位保守置 1（对齐 Compose 对不稳定 lambda 的处理）。
    let mut bindings: Vec<TokenStream2> = Vec::new();
    let mut forwarded: Vec<TokenStream2> = Vec::new();
    let mut bits: Vec<TokenStream2> = Vec::new();
    for (i, arg) in call_args.iter().enumerate() {
        // 字面量都是 'static，可安全做 TypeId 类型擦除比较；
        // 变量路径可能是非 'static 引用，保守标记为变化。
        let comparable = matches!(arg, Expr::Lit(_));
        if is_simple_arg(arg) {
            let binding = format_ident!("__compose_arg_{}", i);
            bindings.push(quote!(let #binding = #arg;));
            if comparable {
                bits.push(quote! {
                    (if ::compose::runtime::compose_changed_bit(&#binding, #site, #i) { 1u32 << #i } else { 0u32 })
                });
            } else {
                bits.push(quote!(1u32 << #i));
            }
            forwarded.push(quote!(#binding));
        } else {
            bits.push(quote!(1u32 << #i));
            forwarded.push(quote!(#arg));
        }
    }

    quote! {{
        let #site: u64 = ::compose::runtime::call_site_hash(
            concat!(file!(), ":", line!(), ":", column!())
        );
        #(#bindings)*
        let #changed = ::compose::runtime::Changed::from_bits(0u32 #( | #bits )*);
        #callee_path(
            ::compose::runtime::composer_for_call(#site, #changed),
            #changed,
            #(#forwarded),*
        )
    }}
    .into()
}

/// 块内 composable 调用自动注入隐藏参数。
///
/// 默认改写 PascalCase 具名调用；可用 `Compose!([Foo, bar], { .. })` 指定白名单。
#[proc_macro]
#[allow(non_snake_case)]
pub fn Compose(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as ComposeInput);
    let mut body = input.body;
    let mut rewriter = CallRewriter { allow: input.allow };
    rewriter.visit_block_mut(&mut body);
    quote!(#body).into()
}

struct CallRewriter {
    allow: Option<Vec<Ident>>,
}

impl CallRewriter {
    fn should_rewrite(&self, ident: &Ident) -> bool {
        if let Some(allow) = &self.allow {
            return allow.iter().any(|allowed| allowed == ident);
        }
        let name = ident.to_string();
        let pascal = name
            .chars()
            .next()
            .map(|c| c.is_uppercase())
            .unwrap_or(false);
        const SKIP: &[&str] = &[
            "Some", "None", "Ok", "Err", "Vec", "String", "Box", "Rc", "Arc", "Cell", "RefCell",
            "HashMap", "HashSet", "Option", "Result", "Self", "DockLayout", "Route", "GroupKey",
            "Counting", "DemoSubcomposePolicy", "VisibilityTransition", "ContentTransform",
            "ImageSource", "DockTarget", "DynamicImage", "Box", "Column", "Row", "Spacer", "Canvas",
            "MaterialTheme", "OverlayHost", "Overlay", "Dialog", "Popup", "PopupWithPosition",
            "ClearOverlays", "ToggleLiquidGlass", "Clickable", "LongClickable", "ComposeNode",
            "LeafNode", "SubcomposeLayout", "PointerInput", "SideEffect", "PlainHelper",
        ];
        pascal && !SKIP.contains(&name.as_str())
    }
}

impl VisitMut for CallRewriter {
    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        visit_mut::visit_expr_mut(self, expr);

        let Expr::Call(call) = expr else { return };
        let Expr::Path(path_expr) = &*call.func else { return };
        if path_expr.qself.is_some() || path_expr.path.segments.len() != 1 {
            return;
        }
        let Some(last) = path_expr.path.segments.last() else { return };
        if !self.should_rewrite(&last.ident) {
            return;
        }
        if compose_call_path(&call.func).is_none() {
            return;
        }

        let callee = &path_expr.path;
        let args = &call.args;
        let rewritten: Expr = parse_quote!(::compose::compose_call!(#callee, #args));
        *expr = rewritten;
    }
}
