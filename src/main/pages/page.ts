// 页面的统一形状:render 整页画一次,update 按数据变化增量刷新,click 处理带 data-* 的按钮

export interface Page {
  id: string
  title: string
  /** 侧栏图标的 SVG path */
  icon: string
  render(root: HTMLElement): void
  update?(root: HTMLElement, topic: 'hub' | 'settings' | 'hooks' | 'usage' | 'update'): void
  click?(el: HTMLElement, root: HTMLElement): unknown
  change?(el: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement, root: HTMLElement): unknown
  /** 离开页面时清理定时器等 */
  leave?(): void
}
