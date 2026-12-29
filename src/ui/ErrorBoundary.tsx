import { Component, type ReactNode } from "react";

export class ErrorBoundary extends Component<{ children: ReactNode }, { error?: Error }> {
  state: { error?: Error } = {};
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="crash">
        <p>No se pudo mostrar esta pantalla.</p>
        <p className="muted">{this.state.error.message}</p>
        <button onClick={() => location.reload()}>Volver a cargar</button>
      </div>
    );
  }
}
