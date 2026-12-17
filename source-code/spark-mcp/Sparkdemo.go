package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/charmbracelet/glamour"
	"github.com/chzyer/readline"
	"github.com/mark3labs/mcp-go/client"
	"github.com/mark3labs/mcp-go/mcp"
	"golang.org/x/term"
)

var (
	apiKey       = "65663c9e92469050616b2a6c6d36a4a0"
	apiSecret    = "YjdkOTUwOTU5NjZmNTA0ZjMwMjNiMzc1"
	httpEndpoint = "https://spark-api-open.xf-yun.com/v1/chat/completions"
)

const (
	ColorReset  = "\033[0m"
	ColorGreen  = "\033[32m"
	ColorYellow = "\033[33m"
	ColorPurple = "\033[35m"
)

func main() {
	// 处理特殊子命令 ./Sparkdemo help
	if len(os.Args) > 1 && os.Args[1] == "help" {
		printHelp()
		return
	}

	// 解析参数
	useText := flag.Bool("text", false, "取消 Markdown 渲染，纯文本输出")
	useMCP := flag.Bool("mcp", false, "开启 MCP 模式")
	mcpDir := flag.String("mcp-dir", "", "指定 MCP 目标目录 (默认 ~/mcp_workspace)")
	flag.Parse()

	ctx := context.Background()
	var mcpClient *client.Client
	var sparkTools []map[string]interface{}

	// 初始化 MCP
	if *useMCP {
		if *mcpDir == "" {
			home, _ := os.UserHomeDir()
			*mcpDir = filepath.Join(home, "mcp_workspace")
		}
		os.MkdirAll(*mcpDir, 0755)

		fmt.Printf("正在启动 MCP 文件系统服务器，工作目录: %s\n", *mcpDir)
		fmt.Println("(首次启动需要下载依赖，请稍候...)")

		var err error
		mcpClient, err = client.NewStdioMCPClient("npx", nil, "-y", "@modelcontextprotocol/server-filesystem", *mcpDir)
		if err != nil {
			fmt.Printf("MCP 启动失败: %v\n", err)
			return
		}
		defer mcpClient.Close()

		initReq := mcp.InitializeRequest{}
		initReq.Params.ProtocolVersion = mcp.LATEST_PROTOCOL_VERSION
		initReq.Params.ClientInfo = mcp.Implementation{Name: "spark-mcp", Version: "1.0"}
		_, err = mcpClient.Initialize(ctx, initReq)
		if err != nil {
			fmt.Printf("MCP 初始化失败: %v\n", err)
			return
		}

		toolsRes, err := mcpClient.ListTools(ctx, mcp.ListToolsRequest{})
		if err != nil {
			fmt.Printf("获取工具失败: %v\n", err)
			return
		}
		sparkTools = convertMCPToolsToSparkFormat(toolsRes.Tools)
		fmt.Printf("✅ MCP 就绪，已加载 %d 个工具。\n", len(sparkTools))
	}

	// 初始化终端交互
	var history []map[string]interface{}
	home, _ := os.UserHomeDir()
	historyFile := filepath.Join(home, "spark_ai_history")

	rl, err := readline.NewEx(&readline.Config{
		Prompt:          ColorGreen + "> ", // 输入全绿
		HistoryFile:     historyFile,
		InterruptPrompt: "^C",
		EOFPrompt:       "exit",
	})
	if err != nil {
		panic(err)
	}
	defer rl.Close()

	printWelcome(*useMCP)

	for {
		input, err := rl.Readline()

		// 回车后立刻重置颜色
		fmt.Print(ColorReset)

		if err == readline.ErrInterrupt || err == io.EOF {
			break
		}

		input = strings.TrimSpace(input)
		if input == "" {
			continue
		}
		if input == "/exit" {
			break
		}
		if input == "/clear" {
			history = nil
			fmt.Println("对话历史已清空。")
			continue
		}

		history = append(history, map[string]interface{}{
			"role":    "user",
			"content": input,
		})

		// 调用星火并处理工具
		err = handleChatAndTools(ctx, &history, mcpClient, sparkTools, *useText)
		if err != nil {
			fmt.Printf("\n[错误] %v\n", err)
			if len(history) > 0 && history[len(history)-1]["role"] == "user" {
				history = history[:len(history)-1]
			}
		}
	}
}

func handleChatAndTools(ctx context.Context, history *[]map[string]interface{}, mcpClient *client.Client, tools []map[string]interface{}, useText bool) error {
	for {
		respMsg, genSpeed, err := callSparkHTTPStream(*history, tools, useText)
		if err != nil {
			return err
		}

		toolCallsRaw, hasToolCalls := respMsg["tool_calls"].([]interface{})

		// 如果没有工具调用，直接结束
		if !hasToolCalls || len(toolCallsRaw) == 0 {
			if genSpeed > 0 {
				fmt.Printf("%s[ Generation: %.1f t/s ]%s\n\n", ColorPurple, genSpeed, ColorReset)
			}
			*history = append(*history, respMsg)
			return nil
		}

		// 将 tool_calls 加入历史
		*history = append(*history, respMsg)

		// 如果没有开启 MCP，但模型非要调用工具
		if mcpClient == nil {
			return fmt.Errorf("模型请求调用工具，但 MCP 未启动")
		}

		// 执行工具
		for _, tcRaw := range toolCallsRaw {
			tc := tcRaw.(map[string]interface{})
			tcID := tc["id"].(string)
			fn := tc["function"].(map[string]interface{})
			fnName := fn["name"].(string)
			fnArgs := fn["arguments"].(string)

			fmt.Printf("%s⚙️ 正在调用工具: %s...%s\n", ColorYellow, fnName, ColorReset)

			var args map[string]interface{}
			json.Unmarshal([]byte(fnArgs), &args)

			req := mcp.CallToolRequest{}
			req.Params.Name = fnName
			req.Params.Arguments = args

			result, err := mcpClient.CallTool(ctx, req)
			resultText := ""
			if err != nil {
				resultText = fmt.Sprintf("Error: %v", err)
			} else {
				for _, c := range result.Content {
					if txt, ok := c.(mcp.TextContent); ok {
						resultText += txt.Text
					}
				}
			}

			*history = append(*history, map[string]interface{}{
				"role":         "tool",
				"tool_call_id": tcID,
				"content":      resultText,
			})
		}
		fmt.Printf("✅ 工具执行完成，正在生成总结...\n\n")
	}
}

func callSparkHTTPStream(history []map[string]interface{}, tools []map[string]interface{}, useText bool) (map[string]interface{}, float64, error) {
	reqBody := map[string]interface{}{
		"model":    "generalv3.5",
		"messages": history,
		"stream":   true,
	}

	if len(tools) > 0 {
		reqBody["tools"] = tools
	}

	jsonBody, _ := json.Marshal(reqBody)
	req, _ := http.NewRequest("POST", httpEndpoint, bytes.NewBuffer(jsonBody))
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Authorization", "Bearer "+apiKey+":"+apiSecret)

	client := &http.Client{}
	resp, err := client.Do(req)
	if err != nil {
		return nil, 0, err
	}
	defer resp.Body.Close()

	if resp.StatusCode != 200 {
		body, _ := io.ReadAll(resp.Body)
		return nil, 0, fmt.Errorf("API error: status=%d, body=%s", resp.StatusCode, string(body))
	}

	// 如果是 Markdown 模式，先保存当前光标位置
	if !useText {
		fmt.Print("\033[s")
	}

	var firstTokenTime time.Time
	var fullContent strings.Builder
	var completionTokens int
	toolCallsMap := make(map[int]map[string]interface{})
	hasToolCalls := false

	scanner := bufio.NewScanner(resp.Body)
	for scanner.Scan() {
		line := scanner.Text()
		if !strings.HasPrefix(line, "data: ") {
			continue
		}
		dataStr := strings.TrimPrefix(line, "data: ")
		if dataStr == "[DONE]" {
			break
		}

		var streamResp struct {
			Choices []struct {
				Delta struct {
					Content   string `json:"content"`
					ToolCalls []struct {
						Index    int    `json:"index"`
						ID       string `json:"id"`
						Type     string `json:"type"`
						Function struct {
							Name      string `json:"name"`
							Arguments string `json:"arguments"`
						} `json:"function"`
					} `json:"tool_calls"`
				} `json:"delta"`
			} `json:"choices"`
			Usage *struct {
				CompletionTokens int `json:"completion_tokens"`
			} `json:"usage"`
		}

		if err := json.Unmarshal([]byte(dataStr), &streamResp); err != nil {
			continue
		}
		if len(streamResp.Choices) == 0 {
			continue
		}

		if streamResp.Usage != nil {
			completionTokens = streamResp.Usage.CompletionTokens
		}

		delta := streamResp.Choices[0].Delta

		// 流式打印并收集文本
		if delta.Content != "" {
			if firstTokenTime.IsZero() {
				firstTokenTime = time.Now()
			}
			fmt.Print(delta.Content)
			fullContent.WriteString(delta.Content)
		}

		// 收集工具调用
		if len(delta.ToolCalls) > 0 {
			hasToolCalls = true
			for _, tc := range delta.ToolCalls {
				if _, ok := toolCallsMap[tc.Index]; !ok {
					toolCallsMap[tc.Index] = map[string]interface{}{
						"id":   tc.ID,
						"type": "function",
						"function": map[string]interface{}{
							"name":      tc.Function.Name,
							"arguments": "",
						},
					}
				}
				fn := toolCallsMap[tc.Index]["function"].(map[string]interface{})
				fn["arguments"] = fn["arguments"].(string) + tc.Function.Arguments
			}
		}
	}

	if err := scanner.Err(); err != nil {
		return nil, 0, err
	}

	// ========== 流式结束处理 ==========
	fullStr := fullContent.String()
	if !useText {
		if fullStr != "" {
			rendered := renderMarkdown(fullStr)
			if rendered == "" {
				rendered = fullStr
			}
			// 恢复光标，清除之前流式打印的原始文本，然后渲染 Markdown
			fmt.Print("\033[u\033[J")
			fmt.Print(rendered)
		} else {
			// 如果模型直接返回工具调用无文本，也要把光标恢复
			fmt.Print("\033[u\033[J")
		}
	} else {
		// 纯文本模式，不擦除，只需确保换行
		if fullStr != "" && !strings.HasSuffix(fullStr, "\n") {
			fmt.Println()
		}
	}

	resultMsg := map[string]interface{}{
		"role":    "assistant",
		"content": fullStr,
	}

	if hasToolCalls {
		var tcs []interface{}
		for i := 0; i < len(toolCallsMap); i++ {
			tcs = append(tcs, toolCallsMap[i])
		}
		resultMsg["tool_calls"] = tcs
		resultMsg["content"] = nil
	}

	genSpeed := 0.0
	if !firstTokenTime.IsZero() {
		if completionTokens == 0 {
			completionTokens = len([]rune(fullStr))
		}
		genTime := time.Since(firstTokenTime).Seconds()
		if genTime > 0 {
			genSpeed = float64(completionTokens) / genTime
		}
	}

	return resultMsg, genSpeed, nil
}

func convertMCPToolsToSparkFormat(mcpTools []mcp.Tool) []map[string]interface{} {
	var res []map[string]interface{}
	for _, t := range mcpTools {
		res = append(res, map[string]interface{}{
			"type": "function",
			"function": map[string]interface{}{
				"name":        t.Name,
				"description": t.Description,
				"parameters":  t.InputSchema,
			},
		})
	}
	return res
}

func printWelcome(useMCP bool) {
	fmt.Println()
	fmt.Println("██████╗  ██╗  ██╗ █████╗ ██╗███████╗███████╗██████╗     █████╗ ██╗")
	fmt.Println("██╔══██╗ ██║ ██╔╝██╔══██╗██║██╔════╝██╔════╝██╔══██╗   ██╔══██╗██║")
	fmt.Println("██║  ██║ █████╔╝ ███████║██║███████╗█████╗  ██████╔╝   ███████║██║")
	fmt.Println("██║  ██║ ██╔═██╗ ██╔══██║██║╚════██║██╔══╝  ██╔══██╗   ██╔══██║██║")
	fmt.Println("██████╔╝ ██║  ██╗██║  ██║██║███████║███████╗██║  ██║   ██║  ██║██║")
	fmt.Println("╚═════╝  ╚═╝  ╚═╝╚═╝  ╚═╝╚═╝╚══════╝╚══════╝╚═╝  ╚═╝   ╚═╝  ╚═╝╚═╝")
	fmt.Println()
	fmt.Println("build      : D-kaiser-spark-mcp-go")
	fmt.Println("model      : spark-v3.5 (Max)")
	if useMCP {
		fmt.Println("modalities : text, mcp enabled")
	} else {
		fmt.Println("modalities : text")
	}
	fmt.Println("========================================")
	fmt.Println(" 输入 /exit 退出 | /clear 清空历史")
	fmt.Println(" 使用 ./Sparkdemo help 查看高级用法")
	fmt.Println("========================================")
}

func printHelp() {
	fmt.Println("星火 V3.5 (HTTP) + MCP 交互终端")
	fmt.Println("用法:")
	fmt.Println("  ./Sparkdemo [options]")
	fmt.Println("")
	fmt.Println("选项:")
	fmt.Println("  help              显示此帮助信息")
	fmt.Println("  -text             取消 Markdown 渲染，纯文本输出")
	fmt.Println("  -mcp              启动 MCP 功能 (默认关闭)")
	fmt.Println("  -mcp-dir <dir>    指定 MCP 工作目录 (默认 ~/mcp_workspace)")
	fmt.Println("")
	fmt.Println("注: 对话历史默认保存至 ~/spark_ai_history")
}

func renderMarkdown(md string) string {
	width := getTerminalWidth()
	r, err := glamour.NewTermRenderer(
		glamour.WithAutoStyle(),
		glamour.WithWordWrap(width),
	)
	if err != nil {
		return md
	}
	out, err := r.Render(md)
	if err != nil {
		return md
	}
	return out
}

func getTerminalWidth() int {
	fd := int(os.Stdout.Fd())
	width := 80
	if term.IsTerminal(fd) {
		if w, _, err := term.GetSize(fd); err == nil {
			width = w
		}
	}
	if width > 120 {
		width = 120
	}
	return width
}