import { Component, type ErrorInfo, type ReactNode } from 'react';

interface Props {
  resetKey: string;
  children: ReactNode;
}

interface State {
  error: Error | null;
}

export class ViewErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidUpdate(prevProps: Props): void {
    if (prevProps.resetKey !== this.props.resetKey && this.state.error !== null) {
      this.setState({ error: null });
    }
  }

  componentDidCatch(_error: Error, _info: ErrorInfo): void {
    // Error is rendered cleanly in the fallback card without crashing the app shell.
  }

  render(): ReactNode {
    if (this.state.error) {
      return (
        <div role="alert" className="card card-pad" style={{ borderColor: 'var(--danger)' }}>
          <h3 className="card-title" style={{ color: 'var(--danger)', marginBottom: 6 }}>
            View encountered a rendering error
          </h3>
          <div className="mono" style={{ fontSize: 12, color: 'var(--ink-muted)', marginBottom: 12 }}>
            {this.state.error.message}
          </div>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            onClick={() => this.setState({ error: null })}
          >
            Retry View
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
