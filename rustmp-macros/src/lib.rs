//! rustmp L2 宏层：为组合函数注入隐藏的 Composer 参数，并在调用点自动穿线。
//!
//! runtime 状态位于隐式运行时上下文（当前唯一 `thread_local` 是基础设施 `RUNTIME`）；
//! 组合函数的**调用方不传 composer**，宏自动注入。
//! 约定：`content`（内容闭包）必须是组合函数的最后一个参数。
//!
//! - `#[composable]`：注入 `composer` 与 `changed`，另生成 `__rustmp_call` 关联函数。
//! - `rustmp_call!(Foo, args..)`：从当前 Composer 派生子调用上下文。
//! - `rustmp_call_default!(Foo, args..)`：调用带尾部默认参数的组合函数。
//! - `Compose! { .. }`：块内 PascalCase 调用自动改写为 `rustmp_call!`。
//! - `stable!(expr)`：在调用点显式声明实参为稳定值，参与按值 changed 比较。
//! - `#[derive(Stable)]`：为自定义类型生成 `Stable` 标记实现。

use proc_macro::TokenStream;
use proc_macro2::{Ident, Span, TokenStream as TokenStream2};
use quote::{format_ident, quote};
use syn::punctuated::Punctuated;
use syn::visit_mut::{self, VisitMut};
use syn::parse::{Parse, ParseStream};
use syn::{
    parse_macro_input, parse_quote, Block, DeriveInput, Expr, FnArg, ItemFn, Pat, Path, Token,
};

/// `#[composable(default(name = expr, ..))]` 中默认参数列表。
struct DefaultEntry {
    name: Ident,
    value: Expr,
}

impl Parse for DefaultEntry {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let name = input.parse()?;
        input.parse::<Token![=]>()?;
        let value = input.parse()?;
        Ok(Self { name, value })
    }
}

#[derive(Default)]
struct ComposableAttr {
    defaults: Vec<(Ident, Expr)>,
}

impl Parse for ComposableAttr {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.is_empty() {
            return Ok(Self::default());
        }
        let key: Ident = input.parse()?;
        if key != "default" {
            return Err(syn::Error::new_spanned(key, "#[composable] 只支持 default(...) 参数"));
        }
        let content;
        syn::parenthesized!(content in input);
        let entries = Punctuated::<DefaultEntry, Token![,]>::parse_terminated(&content)?;
        Ok(Self {
            defaults: entries.into_iter().map(|entry| (entry.name, entry.value)).collect(),
        })
    }
}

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
            Ok(Self { allow: Some(allow), body })
        } else {
            let tokens: TokenStream2 = input.parse()?;
            let body: Block = parse_quote!({ #tokens });
            Ok(Self { allow: None, body })
        }
    }
}

fn rustmp_call_path_with(callee: &Expr, segment: Ident) -> Option<Path> {
    let Expr::Path(expr_path) = callee else { return None };
    if expr_path.qself.is_some() {
        return None;
    }
    let mut path = expr_path.path.clone();
    path.segments.push(parse_quote!(#segment));
    Some(path)
}

fn rustmp_call_path(callee: &Expr) -> Option<Path> {
    rustmp_call_path_with(callee, parse_quote!(__rustmp_call))
}

fn is_simple_arg(expr: &Expr) -> bool {
    matches!(expr, Expr::Path(_) | Expr::Lit(_))
}

fn stable_arg(expr: &Expr) -> Option<Expr> {
    let Expr::Macro(macro_expr) = expr else { return None };
    let last = macro_expr.mac.path.segments.last()?;
    if last.ident != "stable" {
        return None;
    }
    syn::parse2::<Expr>(macro_expr.mac.tokens.clone()).ok()
}

fn bound_to_string(bound: &syn::TypeParamBound) -> String {
    quote!(#bound).to_string()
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

/// 标记一个组合函数。
#[proc_macro_attribute]
pub fn composable(attr: TokenStream, item: TokenStream) -> TokenStream {
    let attr = match syn::parse2::<ComposableAttr>(attr.into()) {
        Ok(attr) => attr,
        Err(error) => return error.to_compile_error().into(),
    };
    composable_impl(attr, item.into()).into()
}

fn composable_impl(attr: ComposableAttr, item: TokenStream2) -> TokenStream2 {
    let func = match syn::parse2::<ItemFn>(item) {
        Ok(func) => func,
        Err(error) => return error.to_compile_error(),
    };

    if func.sig.asyncness.is_some()
        || matches!(func.sig.safety, syn::Safety::Unsafe(_))
        || func.sig.constness.is_some()
    {
        return syn::Error::new_spanned(
            &func.sig,
            "#[composable] 暂不支持 async / unsafe / const fn",
        )
        .to_compile_error();
    }

    let arg_idents = match call_arg_idents(&func) {
        Ok(v) => v,
        Err(e) => return e.to_compile_error(),
    };
    // 约定：content（内容闭包）必须是最后一个参数。
    if let Some(index) = arg_idents.iter().position(|ident| ident == "content") {
        if index + 1 != arg_idents.len() {
            return syn::Error::new_spanned(
                &func.sig,
                "#[composable] 的 content 参数必须是最后一个参数",
            )
            .to_compile_error();
        }
    }
    for (index, input) in func.sig.inputs.iter().enumerate() {
        let FnArg::Typed(arg) = input else { continue };
        let is_closure = match &*arg.ty {
            syn::Type::ImplTrait(impl_trait) => impl_trait
                .bounds
                .iter()
                .any(|bound| bound_to_string(bound).starts_with("Fn")),
            _ => false,
        };
        if is_closure && index + 1 != func.sig.inputs.len() {
            return syn::Error::new_spanned(
                &arg.ty,
                "#[composable] 的内容闭包参数必须是最后一个参数",
            )
            .to_compile_error();
        }
    }

    let mut default_exprs: Vec<Option<Expr>> = vec![None; arg_idents.len()];
    for (name, expr) in &attr.defaults {
        let Some(index) = arg_idents.iter().position(|ident| ident == name) else {
            return syn::Error::new_spanned(name, "默认参数名不在函数参数列表中").to_compile_error();
        };
        default_exprs[index] = Some(expr.clone());
    }
    if let Some(first_default) = default_exprs.iter().position(|expr| expr.is_some()) {
        if default_exprs[first_default..].iter().any(|expr| expr.is_none()) {
            return syn::Error::new_spanned(
                &func.sig,
                "#[composable(default(..))] 只支持尾部连续默认参数",
            )
            .to_compile_error();
        }
    }

    let composer = Ident::new("composer", Span::call_site());
    let changed = Ident::new("__rustmp_changed", Span::call_site());
    let guard = Ident::new("__rustmp_guard", Span::call_site());
    let type_name = func.sig.ident.clone();
    let struct_name = format_ident!("__ComposeType_{}", type_name);

    let mut impl_sig = func.sig.clone();
    impl_sig.ident = parse_quote!(__rustmp_call);
    impl_sig.inputs.insert(0, parse_quote!(#changed: ::rustmp_runtime::runtime::Changed));
    impl_sig
        .inputs
        .insert(0, parse_quote!(mut #composer: ::rustmp_runtime::runtime::Composer));

    let orig_sig = &func.sig;
    let attrs = &func.attrs;
    let vis = &func.vis;
    let original_body = &func.block;
    let site = Ident::new("__rustmp_site", Span::call_site());
    let restart = Ident::new("__rustmp_restart", Span::call_site());

    let returns_unit = match &func.sig.output {
        syn::ReturnType::Default => true,
        syn::ReturnType::Type(_, ty) => {
            matches!(&**ty, syn::Type::Tuple(tuple) if tuple.elems.is_empty())
        }
    };
    let impl_body = if returns_unit {
        quote! {
            let #guard = ::rustmp_runtime::runtime::enterComposer(#composer);
            let #site: u64 = #composer.callSite();
            let #restart = #composer.startRestartGroup(#site, #changed);
            if ::rustmp_runtime::runtime::restartGroupShouldExecute(&#restart) {
                #original_body
            }
            #composer.endRestartGroup();
        }
    } else {
        quote! {
            let #guard = ::rustmp_runtime::runtime::enterComposer(#composer);
            #original_body
        }
    };

    let mut helper_impls = TokenStream2::new();
    if attr.defaults.iter().any(|_| true) {
        let first_default = default_exprs.iter().position(|expr| expr.is_some()).unwrap();
        for arity in first_default..=arg_idents.len() {
            let helper_name = format_ident!("__rustmp_call_{}", arity);
            let mut helper_sig = func.sig.clone();
            helper_sig.ident = helper_name.clone();
            helper_sig.inputs = func
                .sig
                .inputs
                .iter()
                .take(arity)
                .cloned()
                .collect::<Punctuated<FnArg, Token![,]>>();
            helper_sig.inputs.insert(0, parse_quote!(#changed: ::rustmp_runtime::runtime::Changed));
            helper_sig
                .inputs
                .insert(0, parse_quote!(#composer: ::rustmp_runtime::runtime::Composer));

            let mut lets = Vec::new();
            for index in arity..arg_idents.len() {
                let name = &arg_idents[index];
                let expr = default_exprs[index].as_ref().expect("default expr");
                lets.push(quote!(let #name = #expr;));
            }
            helper_impls.extend(quote! {
                #[doc(hidden)]
                #vis #helper_sig {
                    #(#lets)*
                    #type_name::__rustmp_call(#composer, #changed, #(#arg_idents),*)
                }
            });
        }
    }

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
            #helper_impls
        }

        #[allow(non_snake_case)]
        #(#attrs)*
        #vis #orig_sig {
            #type_name::__rustmp_call(
                ::rustmp_runtime::runtime::currentComposer(),
                ::rustmp_runtime::runtime::Changed::UNKNOWN,
                #(#arg_idents),*
            )
        }
    }
}

fn rustmp_call_impl(input: TokenStream, with_defaults: bool) -> TokenStream {
    let args = parse_macro_input!(input with Punctuated::<Expr, Token![,]>::parse_terminated);
    let mut iter = args.into_iter();
    let Some(callee) = iter.next() else {
        return syn::Error::new(Span::call_site(), "rustmp_call! 缺少被调用函数")
            .to_compile_error()
            .into();
    };
    let call_args: Vec<Expr> = iter.collect();
    let callee_path = if with_defaults {
        let segment = format_ident!("__rustmp_call_{}", call_args.len());
        rustmp_call_path_with(&callee, segment)
    } else {
        rustmp_call_path(&callee)
    };
    let Some(callee_path) = callee_path else {
        return syn::Error::new_spanned(
            &callee,
            "rustmp_call! 需要具名函数路径（#[composable] 生成同名类型）",
        )
        .to_compile_error()
        .into();
    };

    let site = Ident::new("__rustmp_site", Span::call_site());
    let source = Ident::new("__rustmp_source", Span::call_site());
    let parent = Ident::new("__rustmp_parent", Span::call_site());
    let changed = Ident::new("__rustmp_changed", Span::call_site());

    let mut bindings: Vec<TokenStream2> = Vec::new();
    let mut forwarded: Vec<TokenStream2> = Vec::new();
    let mut bits: Vec<TokenStream2> = Vec::new();
    for (i, arg) in call_args.iter().enumerate() {
        let (effective, comparable) = match stable_arg(arg) {
            Some(inner) => (inner, true),
            None => (arg.clone(), matches!(arg, Expr::Lit(_))),
        };
        if is_simple_arg(&effective) || comparable {
            let binding = format_ident!("__rustmp_arg_{}", i);
            bindings.push(quote!(let #binding = #effective;));
            if comparable {
                bits.push(quote! {
                    (if #parent.composeChangedBit(&#binding, #site, #i) {
                        1u32 << #i
                    } else {
                        0u32
                    })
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
        let #source: &'static str = concat!(file!(), ":", line!(), ":", column!());
        let #site: u64 = ::rustmp_runtime::runtime::callSiteHash(#source);
        let #parent = ::rustmp_runtime::runtime::currentComposer();
        #(#bindings)*
        let #changed = ::rustmp_runtime::runtime::Changed::fromBits(0u32 #( | #bits )*);
        #callee_path(
            #parent.child(#site, #source, #changed),
            #changed,
            #(#forwarded),*
        )
    }}
    .into()
}

#[proc_macro]
pub fn rustmp_call(input: TokenStream) -> TokenStream {
    rustmp_call_impl(input, false)
}

#[proc_macro]
pub fn rustmp_call_default(input: TokenStream) -> TokenStream {
    rustmp_call_impl(input, true)
}

/// 在调用点声明实参为稳定值：`stable!(value)`。
#[proc_macro]
pub fn stable(input: TokenStream) -> TokenStream {
    input
}

/// 为自定义类型生成 `Stable` 标记实现。
#[proc_macro_derive(Stable)]
pub fn derive_stable(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    quote! {
        impl #impl_generics ::rustmp_runtime::runtime::Stable for #name #ty_generics #where_clause {}
    }
    .into()
}

#[proc_macro]
#[allow(non_snake_case)]
pub fn Compose(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as ComposeInput);
    let mut body = input.body;
    let mut rewriter = CallRewriter { allow: input.allow };
    rewriter.visit_block_mut(&mut body);
    quote!(#body).into()
}

/// `ComposeWith!` 保留为 `Compose!` 的兼容别名；调用方同样不传 Composer。
#[proc_macro]
#[allow(non_snake_case)]
pub fn ComposeWith(input: TokenStream) -> TokenStream {
    Compose(input)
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
            "HashMap", "HashSet", "Option", "Result", "Self", "PlainHelper",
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
        if rustmp_call_path(&call.func).is_none() {
            return;
        }

        let callee = &path_expr.path;
        let args = &call.args;
        let rewritten: Expr = parse_quote!(::rustmp_runtime::rustmp_call!(#callee, #args));
        *expr = rewritten;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composable_allows_zero_argument_function() {
        let tokens = composable_impl(ComposableAttr::default(), quote! { fn Marker() {} });
        let text = tokens.to_string();
        assert!(text.contains("__rustmp_call"), "unexpected expansion: {text}");
        assert!(text.contains("composer"), "unexpected expansion: {text}");
        assert!(text.contains("endRestartGroup"), "unexpected expansion: {text}");
        assert!(!text.contains("compile_error"), "unexpected expansion: {text}");
    }

    #[test]
    fn composable_emits_hidden_call_and_injected_composer() {
        let tokens = composable_impl(
            ComposableAttr::default(),
            quote! { fn Greeting(name: &'static str) {} },
        );
        let text = tokens.to_string();
        assert!(text.contains("__rustmp_call"), "unexpected expansion: {text}");
        assert!(text.contains("composer"), "unexpected expansion: {text}");
        assert!(text.contains("endRestartGroup"), "unexpected expansion: {text}");
    }

    #[test]
    fn composable_generates_arity_helpers_for_defaults() {
        let attr: ComposableAttr = syn::parse2(quote!(default(count = 1_i32))).unwrap();
        let tokens = composable_impl(
            attr,
            quote! { fn Counter(name: &'static str, count: i32) {} },
        );
        let text = tokens.to_string();
        assert!(text.contains("__rustmp_call_1"), "unexpected expansion: {text}");
        assert!(text.contains("__rustmp_call_2"), "unexpected expansion: {text}");
    }

    #[test]
    fn composable_rejects_content_not_in_last_position() {
        let tokens = composable_impl(
            ComposableAttr::default(),
            quote! { fn Bad(content: impl FnOnce(), extra: u32) {} },
        );
        let text = tokens.to_string();
        assert!(
            text.contains("content 参数必须是最后一个参数"),
            "unexpected expansion: {text}"
        );
    }

    #[test]
    fn stable_marker_is_detected_in_call_args() {
        let expr: Expr = parse_quote!(stable!(value));
        assert!(stable_arg(&expr).is_some());
    }
}
