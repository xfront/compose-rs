//! SubcomposeLayout 的兼容请求队列。
//!
//! 常规 [`crate::layout::MeasureCtx::subcompose`] 已在 measure policy 执行期间同步组合，
//! 并返回可立即测量的节点。本模块保留低层队列 API，供需要在布局批次外排队的调用方使用；
//! [`drain_requests`] 必须在没有活跃 RuntimeData 借用时执行。
//!
//! slot key 稳定时，两种路径都通过 `runtime::subcompose_scope` 复用 keyed 作用域。

use std::cell::RefCell;

use crate::runtime::ScopeId;

/// 一个子组合请求（在 measure 期排队）。
struct Request {
    parent: ScopeId,
    slot: u64,
    content: Box<dyn Fn() + 'static>,
}

crate::rt_local! {
    static REQUESTS: RefCell<Vec<Request>> = const { RefCell::new(Vec::new()) };
}

/// measure 期请求按 slot 组合子内容（排队，不立即执行）。
pub fn subcompose(parent: ScopeId, slot: u64, content: impl Fn() + 'static) {
    REQUESTS.with(|r| {
        r.borrow_mut().push(Request {
            parent,
            slot,
            content: Box::new(content),
        })
    });
}

/// 当前排队请求数（供 perform_layout 判断是否需要第二趟）。
pub fn pending() -> usize {
    REQUESTS.with(|r| r.borrow().len())
}

/// 在无 RUNTIME 借用时执行所有排队请求：按 slot keyed 组合，返回是否有请求被处理。
pub fn drain_requests() -> bool {
    let requests: Vec<Request> = REQUESTS.with(|r| r.borrow_mut().drain(..).collect());
    if requests.is_empty() {
        return false;
    }
    for req in requests {
        crate::runtime::subcompose_scope(req.parent, req.slot, req.content);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_queue_drains_once() {
        subcompose(ScopeId(0), 1, || {});
        subcompose(ScopeId(0), 2, || {});
        assert_eq!(pending(), 2);
        // 不实际执行（ScopeId(0) 可能非真作用域），只验证队列语义：
        let n = REQUESTS.with(|r| r.borrow_mut().drain(..).count());
        assert_eq!(n, 2);
        assert_eq!(pending(), 0);
    }
}
